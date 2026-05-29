# RTIC 2 + Embassy Architecture Plan

> **Status: Under Consideration** - documented but not yet implemented.
> Firmware currently uses pure Embassy. Migration target when PTP,
> SD card logging, or hard-real-time safety interlocks are added.

---

## Background and Motivation

The current firmware binaries use `#[embassy_executor::main]` and run all logic
inside a single cooperative async loop. This is appropriate for the initial DAQ
bring-up work but has three concrete failure modes on the trajectory this project
is on:

1. **Safety logic can be stalled.** When an async task blocks (i.e. on a slow SD write
   (multi-sector writes can take 10–200 ms on a cheap card)), no other async task runs.
   The valve FSM tick, fault monitoring, and any other logic sharing the executor are
   delayed by the same amount. A cooperative executor provides no isolation between a
   slow background task and a fast safety-critical one.

2. **PTP timestamps are captured with non-deterministic latency.** The STM32H5 ETH MAC
   writes the TX timestamp into `ETH_MACTXTSSSR`/`ETH_MACTXTSSNR` once, immediately
   after the frame leaves the wire. The register is overwritten by the next frame. In a
   pure Embassy design, this register is read in a cooperative task that the executor
   schedules whenever it gets around to it - potentially tens or hundreds of microseconds
   after the interrupt fires if something else is running. This jitter destroys PTP
   accuracy. See `stm32cube-and-embassy-v2.md §PTP` for the full analysis.

3. **No static preemption guarantee.** There is currently no compile-time proof that
   a low-priority operation (logging, a CAN retransmit loop, Ethernet DMA management)
   cannot delay a high-priority one. As the firmware grows, this becomes increasingly
   hard to reason about by inspection.

RTIC 2 + Embassy addresses all three by adding a *hardware-priority layer* on top of
Embassy's async executor. Async tasks continue to work exactly as before. Hardware-backed
tasks at elevated priorities are guaranteed to preempt everything below them with ISR
latency (100–300 ns on Cortex-M33 at 250 MHz), regardless of what the async executor is
doing.

---

## System Model

```
                  ┌───────────────────────────────────────────────┐
                  │              NVIC priority levels              │
                  │                                                 │
 highest ──  P4  │  Safety interlocks  ·  PTP timestamp capture  │
             P3  │  FSM tick (TIM-driven)  ·  ADC DRDY handler   │
             P2  │  CAN RX/TX  ·  Ethernet RX/TX IRQ             │
 lowest  ──  P1  │  Embassy executor: logging · SD · non-critical │
                  └───────────────────────────────────────────────┘

Hardware tasks (P2–P4): run directly as ISR, zero executor involvement.
Async tasks (P1): run under Embassy's executor, cooperative among themselves.
Message channels (RTIC): move data from hardware tasks to async tasks without locks.
```

No task at P1 can delay any task at P2–P4. The compiler enforces this; it is not
a runtime check.

---

## Priority Assignments

### valve-driver

| Priority | Task | Binding | Rationale |
|----------|------|---------|-----------|
| P4 | `safety_interlock` | EXTI (key switch, bus loss) | Must respond within one tick regardless of system state |
| P3 | `fsm_tick` | TIM2 (10 ms overflow) | Valve FSM must tick on time; preempts all communication and logging |
| P2 | `fdcan_rx` | FDCAN1 RX FIFO 0 | Command ingestion; must not be starved by SD writes |
| P2 | `ptp_eth` | ETH MAC IRQ | TX timestamp capture in ISR context; RX descriptor processing |
| P1 | `telemetry` | async | RTT logging, future SD card writes, watchdog kicking |

### thermocouple / load-cell / pressure (future)

| Priority | Task | Binding | Rationale |
|----------|------|---------|-----------|
| P3 | `adc_drdy` | EXTI (nDRDY line) | Sample data captured at interrupt edge; no scheduler delay |
| P2 | `eth_rx` | ETH MAC IRQ | PTP RX timestamp from DMA descriptor |
| P2 | `ptp_eth` | ETH MAC IRQ (shared) | TX timestamp capture |
| P1 | `publish` | async | Format and send samples over UDP/TCP; write to SD |

On the sensor boards the immediate benefit is the DRDY interrupt becoming a hardware task.
Currently each board polls DRDY inside an async loop; this is fine at 20 SPS but becomes
a latency problem at higher rates or under load.

---

## Resource Model

RTIC's `#[shared]` resources are protected by the *priority ceiling protocol* (PCP).
For any resource declared shared between tasks at different priorities, RTIC emits a
`lock()` call that raises the NVIC mask to the ceiling priority for the duration of
the critical section. No task above the ceiling can be delayed; tasks at or below the
ceiling cannot preempt during the lock.

```rust
#[rtic::app(device = embassy_stm32::pac, dispatchers = [TIM3])]
mod app {
    #[shared]
    struct Shared {
        fsm:       ValveFsm,         // shared between P3 tick and P2 CAN command handler
        ptp_state: PtpState,         // shared between P4 ETH ISR and P1 clock-steering task
    }

    #[local]
    struct Local {
        valve_pins: ValvePins,       // owned exclusively by fsm_tick; no lock needed
        led_fault:  Output<'static>, // owned exclusively by fsm_tick
        buss_stat:  Input<'static>,  // owned exclusively by safety_interlock
    }
    // ...
}
```

`valve_pins` is `#[local]` to `fsm_tick` - it is never shared, so no lock is ever
taken on the critical path. `fsm` is `#[shared]` because `fdcan_rx` (P2) needs to
post commands to it; the PCP ceiling is P3, so the lock is a sub-microsecond critical
section that briefly masks TIM2 overflow.

---

## PTP Timestamp Capture Pattern

The TX timestamp problem (see motivation above) is solved by making the ETH MAC interrupt
a P4 hardware task. The PTP *protocol* itself - BMCA, sync/follow-up, delay-req/resp,
announce, clock filter - is handled by [**statime**](https://github.com/pendulum-project/statime),
a `no_std`-compatible IEEE 1588v2 library. The division of responsibility is clean:

- **RTIC P4 hardware task**: capture hardware timestamps from MAC registers (the part that
  needs ISR-level latency); statime has no role here.
- **Embassy P1 async task**: run statime's protocol instance, feed it packets + timestamps
  from the P4 task, apply clock corrections it computes.

```rust
/// Shared between the P4 ETH ISR and the P1 statime task.
/// Carries raw MAC timestamp values to be consumed by statime.
struct PtpTimestamps {
    tx: Option<(u32, u32)>,   // (sec, nsec) latched in ISR
    rx: Option<(u32, u32)>,   // from DMA descriptor, also latched in ISR
}

#[task(binds = ETH, priority = 4, shared = [ptp_timestamps])]
fn eth_mac_irq(cx: eth_mac_irq::Context) {
    let mac = unsafe { &*stm32h5::ETH::ptr() };

    // TX timestamp: register holds the most-recent TX timestamp.
    // MACTSSTS bit in MACISR indicates a new one is ready.
    // Must be read before the next frame is transmitted (~1 µs window).
    if mac.macisr.read().txstsis().bit_is_set() {
        let sec  = mac.mactxtsssr.read().txtsss().bits();
        let nsec = mac.mactxtssnr.read().txtssns().bits();
        cx.shared.ptp_timestamps.lock(|ts| ts.tx = Some((sec, nsec)));
        mac.macisr.modify(|_, w| w.txstsis().set_bit()); // clear
    }

    // RX timestamps come from the DMA descriptor when the frame is handed up.
    // Extracted here or in the DMA completion path.
}

/// Runs at P1 under Embassy's executor.
/// Owns a statime `Port` and drives the full PTP state machine.
#[task(priority = 1, shared = [ptp_timestamps])]
async fn ptp_task(cx: ptp_task::Context) {
    let mut port = statime::Port::new(/* clock, network port */);

    loop {
        // Drain timestamps produced by the P4 ISR.
        let ts = cx.shared.ptp_timestamps.lock(|ts| ts.tx.take());
        if let Some((sec, nsec)) = ts {
            port.handle_send_timestamp(Timestamp { sec, nsec });
        }

        // Drive statime's state machine (timer events, incoming packets).
        port.poll().await;

        // statime calls Clock::adjust when it needs to steer the hardware clock.
        // Clock::adjust writes ETH_MACSSIR to apply the correction.
    }
}
```

The ISR does the minimum: capture, store, clear the flag. Everything else - offset
computation, clock filter, BMCA, message generation - is statime's job at P1.

### PTP HAL status on embassy-stm32 (as of May 2026)

`embassy-stm32`'s ETH driver for STM32H5 does not expose a PTP API. RX timestamps are
written into DMA descriptors by the MAC hardware but are not surfaced through
`embassy-net`. TX timestamps are not captured at all - the driver does not read
`ETH_MACTXTSSSR` in its interrupt handler.

**Statime** handles the PTP protocol without depending on a framework-level PTP API; it
only needs raw packet send/receive (via an `embassy-net` UDP socket on ports 319/320)
and a `Clock` implementation. What statime cannot provide is low-jitter timestamp
capture - that still requires the RTIC P4 hardware task reading the MAC register in ISR
context. The net result: the driver gap does not block a working PTP implementation, but
it does require the RTIC hardware task to co-exist with the embassy-stm32 ETH driver's
normal DMA interrupt handling (see open questions below).

---

## Migration Path

The migration is designed to be incremental, board by board.

### Phase 1 - valve-driver (first; highest urgency)

1. Replace `#[embassy_executor::main]` with `#[rtic::app]`.
2. Move init into `#[init]` - peripheral setup is identical; only the entry point
   annotation changes.
3. Convert the 10 ms loop into a `#[task(binds = TIM2, priority = 3)]` hardware task.
   TIM2 is configured in `#[init]` to overflow at 10 ms and generate an update
   interrupt.
4. Wire key-switch and bus-loss GPIOs to EXTI lines; make them a `#[task(binds = EXTIn,
   priority = 4)]` hardware task that drives the FSM directly to SAFE without waiting
   for the next TIM2 tick.
5. Move FDCAN receive into a `#[task(binds = FDCAN1_IT0, priority = 2)]` hardware task.
6. Keep telemetry (RTT logging) as an async P1 task under Embassy's executor.

No change to `valve-fsm` or `ips4140hq` crates - only the firmware binary changes.

### Phase 2 - pressure and thermocouple

1. Convert DRDY polling loops to EXTI hardware tasks at P3.
2. Move Ethernet MAC interrupt to P2 RTIC hardware task for PTP groundwork.
3. Add a P1 async task for `embassy-net` packet processing and future SD logging.

### Phase 3 - PTP bringup

1. Add `statime` to the workspace dependencies.
2. Implement `statime::Clock` backed by the STM32H5 MAC hardware timestamp counter;
   `Clock::now()` reads `ETH_MACSTSR`/`ETH_MACSTNR`, `Clock::adjust()` writes `ETH_MACSSIR`.
3. Implement `statime::NetworkPort` using an `embassy-net` raw UDP socket on ports 319/320.
4. Implement TX timestamp capture in the P4 ETH hardware task (see pattern above).
5. Implement the `ptp_task` async task at P1 that feeds packets + timestamps into statime
   and applies the clock corrections it produces.
6. Add PHY PPS output via the MAC's `ETH_MACPPSCTRL` register (the LAN8742A has no internal
   PPS hardware; PPS is driven by the STM32H5 MAC).
7. Validate against `linuxptp` (`ptp4l`) as the grandmaster.

---

## Open Questions

- **Monotonic clock for RTIC:** RTIC needs a monotonic timer for software task
  scheduling. `rtic-monotonics` supports STM32 TIM-based monotonics and should work
  with TIM6 (not used by Embassy's time driver on H5, which uses TIM2/TIM5 depending
  on config). Needs verification against `embassy-time`'s timer selection on H563.

- **Embassy-net + RTIC:** The ETH DMA interrupt must be shared between RTIC's hardware
  task (for PTP timestamps) and Embassy-stm32's ETH driver (for packet DMA). The pattern
  is: hardware task reads timestamp registers and clears the PTP interrupt flag, then
  calls the Embassy DMA handler. This requires access to embassy-stm32 internals and
  may require a thin fork or PR upstream.

- **LAN8742A PTP behaviour:** The LAN8742A has no internal PTP timestamp hardware. All
  timestamping is done by the STM32H5 MAC. This is standard for end-nodes (not PTP
  transparent clocks) and is fine for our use case. The PHY's RMII clock is sourced from
  the MCU's 50 MHz clock output, which is itself derived from the 25 MHz HSE crystal.
  Clock quality affects PTP accuracy; a TCXO reference would improve long-run stability.

- **One-step vs two-step PTP:** One-step mode (timestamp inserted into the PTP header
  in hardware at TX) reduces jitter but requires the MAC to modify the outgoing frame.
  Two-step (timestamp sent in a follow-up message) is simpler to implement and is what
  statime supports for embedded targets. Two-step is the initial target.

- **Statime `NetworkPort` and `embassy-net`:** Statime requires a `NetworkPort` that can
  send and receive raw UDP on PTP ports 319 (event) and 320 (general). An `embassy-net`
  `UdpSocket` bound to those ports covers the receive side cleanly. The send path for
  event messages (sync, delay-req) must also record the TX timestamp, which means the
  hardware task and the async send call must be coordinated. The recommended pattern: post
  the statime-requested packet through a channel from the P1 async task, send it from a
  P2 task that can signal the P4 ISR to latch the next TX timestamp.

- **Priority of Embassy's time driver:** Embassy's internal time driver uses a hardware
  timer interrupt. Its NVIC priority must be set lower than the RTIC safety tasks
  (P1 or P2) to avoid priority inversion. This is configured in `embassy_stm32::init`
  via `Config::default().rcc(...)` and the `NVIC_PRIO_BITS` settings. Needs validation
  that Embassy does not claim a priority that conflicts with RTIC's hardware tasks.
