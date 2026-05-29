# Embedded Toolchain Comparison - v2

---

## Introduction

In aerospace, you are often only given a single chance to get something right. A
segfault, use-after-free, or any other bug can easily end in a catastrophic, expensive,
and potentially fatal accident. Correctness comes first.

We are moving from Teensy development boards to fully integrated STM32 boards - taking
bare chips and creating complete solutions rather than carrier boards. This gives us
complete control over hardware and software and lets us retire the Arduino code.

Arduino is a bad fit because it trades performance and safety for ease of use:

- Incomplete peripheral exposure
- No clock configuration
- No HAL-level debugging
- Limited control over memory layout
- Wasted CPU cycles from runtime IO checks
- Slow SPI/I2C
- Limited DMA options
- Little control over power states
- Toolchain locked to old forks and outdated versions

Even one of these would be disqualifying. All of them combined, in a safety-critical
propulsion context, is untenable.

---

## STM32Cube

**Key terms:**

- **STM32CubeMX** - GUI tool for pin configuration, clock setup, and project skeleton
  generation. The source-of-truth for pin assignments (`.ioc` files) in this project.
- **STM32CubeIDE** - Eclipse-based IDE. Functional and mature; the VSCode extension
  is still incomplete as of mid-2025.
- **ST-Link** - ST's proprietary debugger. Works; our lab is standardised on
  probe-rs/PyOCD instead.

ST's toolchain is complete, well-supported, and ubiquitous enough that it belongs on a
resume. Decades of forum posts exist for almost any peripheral problem.

It is not, however, well-documented *at the HAL level*. Documentation frequently trails
hardware by a revision cycle, middleware quality is uneven, and peripheral support is
sometimes conspicuously absent until an undocumented HAL patch. Our previous attempt to
ship a thermocouple DAQ board using STM32Cube + LwIP on the STM32H5 failed to reach
hotfire in time because the LwIP port for H5 was based on a community blog post, not
official support. That failure cost the club hundreds of dollars, days of effort, and
complicated the root-cause analysis for YF.

Eclipse has also meaningfully fallen behind VSCode, and the lock-in to ST's toolchain is
a real long-term risk.

---

## Rust

**Key terms:**

- **rustup** - toolchain installer.
- **rustc** - compiler; invoked indirectly through cargo.
- **cargo** - the full-stack build, test, and package tool. One command gets you from
  source to binary.

Rust is a modern, memory-safe systems language that competes directly with C++. The
borrow checker eliminates at compile time the entire class of memory bugs - use-after-free,
data races, dangling references - that account for the majority of CVEs in safety-critical
C/C++ firmware. For embedded `no_std` targets there is no runtime, no allocator, and no
OS: the zero-cost abstractions are genuinely zero-cost.

For comparison, the UDP implementation in smoltcp (which Embassy wraps) versus LwIP:
- [smoltcp udp.rs](https://github.com/smoltcp-rs/smoltcp/blob/main/src/socket/udp.rs)
- [LwIP udp.c](https://github.com/STMicroelectronics/stm32-mw-lwip/blob/master/src/core/udp.c)

Neither is unreadable, but smoltcp is comprehensible without a reference manual, and
`cargo doc` generates browseable API docs for every dependency. In STM32Cube you are
routinely reading the RM0481 and HAL source simultaneously to understand what a function
actually does.

Tooling: install `cargo` and `probe-rs`. Add four VSCode extensions
(`rust-analyzer`, `Debugger for probe-rs`, `dependi`, `Even Better TOML`). A working
debug session takes minutes, not hours.

**Honest shortcomings:**

Rust does not prevent logic errors. The borrow checker enforces correct ownership but
cannot verify that your valve sequencing is correct - that is still your job. The
language has sharp edges: lifetimes, trait object vs generic tradeoffs, and the
no-alloc constraint on bare-metal targets trip up new contributors. The ecosystem is
rapidly maturing, which is different from *mature* - some drivers (the original
`max31856-rs` was abandoned and partially broken) require writing your own.

**Industry adoption (updated):** As of 2025, Rust is in the Linux kernel, Android
userspace, Windows kernel driver model, and the US Government's memory-safety policy.
CalPoly and other USLI teams have adopted it. "Future thing" has become "present and
accelerating." It is still not the default in most aerospace organisations, but the
trajectory is clear.

**APRL policy:** Unless there is a showstopper bug, we do not ship new firmware versions
after a module is complete. The risk of introducing a regression while fixing a minor bug
is greater than the value of the fix.

---

## Embassy-rs

Embassy is the dominant async framework for embedded Rust. It provides:

- A cooperative async executor backed by hardware interrupt wakeups
- Peripheral HALs for STM32, nRF, RP2040, and others (`embassy-stm32`)
- A network stack (`embassy-net` wrapping smoltcp)
- Time management (`embassy-time`) with hardware timer backends
- Synchronisation primitives safe for use across task boundaries
  (`embassy-sync`)

### What it does well

Embassy's async model maps naturally onto the "wait for hardware event, process, repeat"
pattern that most DAQ firmware follows. A task `await`-ing on a DRDY pin consumes exactly
zero CPU and zero stack beyond its own frame. Peripheral sharing via `RefCell` bus
devices is clean. Startup is a single `embassy_stm32::init(Default::default())` call.

### The cooperative scheduling caveat

Embassy's executor is *cooperative*: a task runs until it yields (awaits something). If
a task never yields - or if a future it awaits holds a lock and the lock holder is
slow - higher-level logic can stall.

```
Task A: FSM tick (10 ms period, must not be delayed)
Task B: SD card write (variable 1–200 ms, blocking on SPI)

Pure Embassy: if B holds the executor while writing a sector, A is delayed.
```

This is not a theoretical concern. `embedded-sdmmc` performs multi-block writes that
can hold the executor for tens of milliseconds on slow cards. For the current firmware
this is acceptable because nothing is truly hard-real-time yet. When PTP clock steering
and valve FSM safety logic run on the same boards, it will not be acceptable.

### The shared-resource problem

Sharing a peripheral between a normal task and an interrupt handler in pure Embassy
requires a critical-section mutex:

```rust
static LED: CriticalSectionMutex<RefCell<Option<Output<'static>>>> =
    CriticalSectionMutex::new(RefCell::new(None));

// In main:
LED.lock(|cell| { *cell.borrow_mut() = Some(led); });

// In ISR:
#[interrupt]
fn EXTI0() {
    LED.lock(|cell| {
        if let Some(ref mut led) = *cell.borrow_mut() { led.toggle(); }
    });
}
```

This is correct, but verbose, and requires every shared resource to be `Option`-wrapped
and globally static. RTIC 2 eliminates all of this with its resource model (see below).

---

## RTIC 2 + Embassy

> **This is the architecture this project is planning to adopt.** See
> `rtic-embassy-architecture.md` for the full design. This section gives the conceptual
> background.

### What RTIC 2 is

RTIC (Real-Time Interrupt-driven Concurrency) version 2 is a framework that provides
*hardware-priority task scheduling on top of Embassy's async executor*. The two are not
competing runtimes - RTIC 2 uses Embassy's executor for its async software tasks. The
`#[rtic::app]` macro generates the vector table entries and priority ceiling assignments;
Embassy's executor runs the async work within RTIC's scheduler.

This is a single, coherent runtime - not two systems bolted together.

### How the priority model works

RTIC maps directly onto the Cortex-M NVIC. Each task gets a hardware priority level.
Lower numbers = lower priority (background); higher numbers = higher priority (foreground).

```
P4  hardware task, runs directly as ISR - preempts everything
P3  hardware task (timer-driven) - preempts P1/P2
P2  hardware task (peripheral IRQ) - preempts P1
P1  async software task (Embassy executor) - background work
```

Resources (peripherals, state) declared in `#[shared]` are protected by the
*priority ceiling protocol* - the compiler enforces that a lower-priority task cannot
access a resource while a higher-priority task might be using it. No `Mutex` wrapper
needed; the borrow is just `cx.shared.resource.lock(|r| { ... })` and the lock is a
zero-cost critical section whose width equals exactly the protected region.

### Eliminating the shared-resource boilerplate

The embassy LED example above becomes:

```rust
#[rtic::app(device = embassy_stm32::pac)]
mod app {
    #[shared]
    struct Shared { led: Output<'static> }

    #[local]
    struct Local {}

    #[task(binds = EXTI0, priority = 2, shared = [led])]
    fn exti_handler(cx: exti_handler::Context) {
        cx.shared.led.lock(|led| led.toggle());
    }

    // async background task at priority 1 can also use it:
    #[task(priority = 1, shared = [led])]
    async fn blink(cx: blink::Context) {
        loop {
            cx.shared.led.lock(|led| led.set_high());
            Timer::after_millis(200).await;
            cx.shared.led.lock(|led| led.set_low());
            Timer::after_millis(200).await;
        }
    }
}
```

No `Option`, no `RefCell`, no `static`. The compiler guarantees mutual exclusion at the
priority ceiling.

### Performance

The v1 doc cited a 2022 blog post claiming "Embassy has drastically better performance
than RTIC." That benchmark compared RTIC 1.x (which had its own executor) against
Embassy. **RTIC 2 uses Embassy's executor for async tasks; the comparison is
meaningless.** Hardware tasks in RTIC 2 are ISR handlers with zero scheduler overhead -
they are literally faster than anything Embassy can schedule cooperatively.

---

## PTP on STM32H5: Embassy vs RTIC

This section documents a concrete and important limitation of pure Embassy on the
STM32H5 for the Precision Time Protocol use case.

### What PTP requires

IEEE 1588v2 (PTP) timestamps individual Ethernet frames at the moment they physically
enter or leave the MII/RMII interface, using dedicated hardware counters in the Ethernet
MAC. The STM32H563 ETH MAC does this via:

- **RX timestamps**: written into the DMA receive descriptor at the moment the SFD is
  received. Available when the DMA transfers the descriptor to the CPU.
- **TX timestamps**: written into `ETH_MACTXTSSSR`/`ETH_MACTXTSSNR` after the frame
  leaves the wire. **These registers hold only the most recent TX timestamp and are
  overwritten by the next transmitted frame.** There is a narrow window - typically
  under 1 μs at 100 Mbit - during which the application must read them.

Clock steering requires computing the offset between local time and grandmaster time
from these timestamps and adjusting `ETH_MACSSIR` (sub-second increment register) to
slew the hardware clock. For sub-microsecond accuracy the entire path from frame
departure to timestamp readout must have bounded latency.

### Why pure Embassy falls short for PTP TX timestamps

Embassy's interrupt handling works as follows: hardware interrupt fires → Embassy's
internal waker is notified → the interrupt is masked → the relevant task is scheduled to
run the next time the executor polls it. **The timestamp register is read in the task,
not in the ISR.** Between the interrupt firing and the task running, other tasks may
execute.

On a lightly-loaded board with a single async task this jitter is small (~1–5 μs).
Under realistic load - simultaneous ADC DMA, CAN frame processing, or a stalled SD card
write - the jitter can easily reach 50–500 μs, which is larger than the timestamp
register window and larger than PTP's accuracy target.

The protocol implementation will use [**statime**](https://github.com/pendulum-project/statime),
a `no_std`-compatible IEEE 1588v2 library from the Pendulum Project. Statime handles the
full protocol stack - BMCA, sync/follow-up, delay-req/resp, announce, and clock filter -
without caring about the executor or network stack. You provide it with a `NetworkPort`
(raw UDP send/receive on ports 319/320) and a `Clock` (read the hardware counter, apply
a correction), and it drives the state machine. Using statime means the protocol itself
is not the concern; the concern remains *timestamp capture latency*.

**Summary of pure Embassy PTP problems on STM32H5:**

| Problem | Impact |
|---------|--------|
| TX timestamp register read in cooperative task context | Up to 500+ μs jitter under load; can miss the register window entirely if a long-running task precedes it |
| RX timestamps not surfaced by `embassy-net` | Need raw descriptor access alongside the stack |
| `embassy-net`/smoltcp has no PTP socket model | Statime's `NetworkPort` needs raw UDP access; requires a bypass or a dedicated raw socket on ports 319/320 |
| No clock-steering API in driver | Statime computes corrections and calls `Clock::adjust`; the implementation writes directly to `ETH_MACSSIR` - manageable, but entirely outside the driver |

### How RTIC 2 fixes this

With RTIC, the Ethernet MAC interrupt is a **hardware task at priority 4**. It runs
*directly as the interrupt service routine* - no executor involvement, no cooperative
scheduling. The body of the task reads the TX timestamp register in ISR context:

```rust
#[task(binds = ETH, priority = 4, shared = [ptp_state])]
fn eth_irq(cx: eth_irq::Context) {
    let mac = unsafe { &*ETH::ptr() };

    // Read TX timestamp - guaranteed to happen before any lower-priority task
    if mac.macisr.read().txstsis().bit_is_set() {
        let ts_sec  = mac.mactxtsssr.read().txtsss().bits();
        let ts_nsec = mac.mactxtssnr.read().txtssns().bits();
        cx.shared.ptp_state.lock(|s| s.record_tx_timestamp(ts_sec, ts_nsec));
    }

    // Normal DMA completion handling...
}
```

The PTP protocol runs as a P1 async task under Embassy's executor using
[statime](https://github.com/pendulum-project/statime). Statime consumes the latched
timestamps from `ptp_state`, drives the BMCA and sync/delay state machine, and calls
`Clock::adjust` when it needs to steer the hardware clock. The P4 ISR provides the one
thing statime cannot: deterministic timestamp capture.

**What this gains:**

| Concern | RTIC 2 + statime approach |
|---------|--------------------------|
| TX timestamp capture latency | Bounded by interrupt latency only (~100–300 ns); register always read within the safe window |
| Protocol implementation | Statime handles BMCA, sync/follow-up, delay-req/resp - no hand-rolling required |
| PTP alongside normal networking | P4 hardware task handles timestamps; P1 async task runs statime and embassy-net side by side |
| SD card stall | SD writes at P1 cannot delay the P4 ETH interrupt handler |
| Clock steering | Statime calls `Clock::adjust`; implementation writes `ETH_MACSSIR` - one place, clearly owned |

---

## Summary: Which to Use

For APRL's current ALI-2 ground station (as of May 2026), the decision is:

**Use RTIC 2 + Embassy.**

Pure Embassy is the right starting point for new firmware. Once PTP, SD card logging, and
valve safety interlocks are added to the same executables, a cooperative-only scheduler
creates real risks: jitter on PTP timestamps, potential FSM tick delays from slow I/O,
and no static guarantee that a low-priority task cannot stall a safety-critical one.

RTIC 2 + Embassy adds a hardware-priority layer on top of Embassy without replacing it.
Async tasks still benefit from Embassy's ergonomic await-based model. Hardware tasks
get ISR-level determinism. The migration path is incremental: keep async tasks as-is,
elevate safety-critical paths to hardware tasks.

**When pure Embassy is fine:** Sensor boards with no safety-critical logic and no PTP
requirement (the current thermocouple and load-cell boards) can stay on pure Embassy
until they need the features RTIC adds.

---

## Ancillary Tools

### Ferrocene

A verified, open-source Rust toolchain for safety-critical applications. Paid certified
builds are available ($25/month/seat) for functional-safety compliance. As of 2025,
Ferrocene is certified for IEC 26262 (automotive) and IEC 61508 (industrial) but **not
yet for DO-178C (aerospace)**. For APRL's current scope, the upstream stable toolchain
is sufficient. Ferrocene is worth revisiting if the project ever targets DO-178C
compliance.

### flip-link

[flip-link](https://github.com/knurling-rs/flip-link) reverses the stack growth
direction so stack overflow causes a hardware exception (and a logged fault) rather than
silent data corruption. Enabled in this project's `Embed.toml`. Note that STM32Cube does
*not* do this by default - it requires manually placing the stack at the bottom of RAM
and enabling an MPU stack guard.

### defmt

Deferred formatting: structured RTT logging with sub-100-byte binary encoding on the
target and formatting done on the host. Orders of magnitude faster than `printf`-style
logging, with negligible flash impact. [A custom global logger can forward defmt output
over Ethernet](https://defmt.ferrous-systems.com/global-logger) for deployed boards
without SWD access; this is on the ALI-2 roadmap.

### embedded-test

[embedded-test](https://github.com/probe-rs/embedded-test) runs Rust's standard `#[test]`
harness directly on hardware via probe-rs. Equivalent does not exist in the C/C++ world
without custom tooling. Used in this project for on-chip driver validation.

### Useful links

- [AeroRust](https://aerorust.org/catalogue/)
- [awesome-embedded-rust](https://github.com/rust-embedded/awesome-embedded-rust)
- [heapless](https://docs.rs/heapless/latest/heapless/)
- [smoltcp](https://github.com/smoltcp-rs/smoltcp)
- [RTIC book](https://rtic.rs/2/book/en/)
- [RTIC vs Embassy vs the world](https://rtic.rs/2/book/en/rtic_vs.html)
- [statime](https://github.com/pendulum-project/statime) - `no_std` IEEE 1588v2 PTP implementation
- [ethercrab](https://github.com/ethercrab-rs/ethercrab) (EtherCAT if we ever need it)
