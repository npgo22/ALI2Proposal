# Ground Station Networking: PTP Setup and Packet Batching

---

## PTP and OpenC3

OpenC3 is unaware of PTP. It timestamps received packets using the Linux system clock.
PTP's job is to keep that system clock synchronized to the same grandmaster the firmware
boards are slaved to, so that OpenC3's logged timestamps are traceable to the same
timebase as the on-board sample timestamps.

The two sides are entirely decoupled:

```
[STM32H5 boards]                   [Ground station server]
  statime (slave)  ←── PTP ───→  ptp4l (grandmaster)
  sample timestamp                phc2sys → system clock
                                  OpenC3 logs with system clock
```

### What to run on the server

**`linuxptp`** (`ptp4l` + `phc2sys`) is the standard choice. It ships in every major
Linux distro (`apt install linuxptp`).

```sh
# Start ptp4l as grandmaster on the DAQ network interface
sudo ptp4l -i eth0 -m --masterOnly 1

# Keep the Linux system clock synced to the PTP hardware clock
sudo phc2sys -s CLOCK_REALTIME -c eth0 -w -m
```

If the server NIC supports hardware timestamping (check with `ethtool -T eth0` — most
modern NICs do), accuracy is sub-microsecond. Without HW timestamps, software-only mode
gives ~1–5 μs, which is still useful for correlating events across boards at the
millisecond level.

OpenC3 requires no PTP-specific configuration. Once `phc2sys` is running, the system
clock is disciplined and OpenC3 timestamps are automatically synchronized.

> **Note:** If you want GPS-disciplined absolute time rather than just inter-board
> synchronization, add a GPS receiver with PPS output feeding `gpsd` + `chrony` on
> the server, and configure `ptp4l` to use `chrony` as its reference. For ground test
> purposes, local grandmaster accuracy is almost certainly sufficient.

---

## Packet Batching for High-Rate ADCs

### The problem

OpenC3's decommutation cost is **per-packet**, not per-byte. At 1 conversion per packet,
the pressure transducers (~200 SPS/chip × 2 chips = 400 packets/sec from 8 channels)
and future higher-rate configurations generate enough packets that decommutation CPU
becomes a bottleneck before network bandwidth does. The ALI system hit this at 125 Hz
effective rate; the problem scales directly with packet rate.

This was documented as a known issue in the original COSMOS-based system and solved by
batching. OpenC3 (v5+) substantially improved decommutation throughput over COSMOS v4,
but the correct approach is still to batch — it reduces CPU load, reduces network
overhead, and makes timestamp handling cleaner with PTP.

### The solution

Each UDP packet carries **N sample sets** rather than one. OpenC3 declares each sensor
column as an array of length N instead of a scalar. Decommutation cost stays flat per
packet regardless of N.

**Suggested batch sizes (tunable):**

| Board | ADC | Approx SPS | Suggested N | Resulting packet rate |
|-------|-----|-----------|-------------|----------------------|
| pressure-1B | ADS131A04 ×2 | 400 aggregate (4ch × 2) | 10 | ~40 pkt/s |
| load-cell-1A | ADS124S08 ×1 | 20 | 1 | 20 pkt/s (no benefit from batching here) |
| thermocouple-2A | MAX31856 ×2 | ~7 (each) | 1 | ~14 pkt/s |

### Packet structure

```
┌──────────────────────────────────────────────────────┐
│ Header (fixed)                                        │
│   board_id        u8                                  │
│   sequence_num    u32          (wrapping)             │
│   base_timestamp  u64          (nanoseconds, PTP)     │
│   sample_period   u32          (nanoseconds, fixed)   │
│   n_samples       u8           (actual count in frame)│
├──────────────────────────────────────────────────────┤
│ Samples[0..N]                                         │
│   ch[0..M]        i32 × M      (raw ADC counts)       │
└──────────────────────────────────────────────────────┘
```

`base_timestamp` is the hardware timestamp of the **first sample** in the batch, taken
from the PTP-synchronized firmware clock at the DRDY interrupt. Subsequent samples are
at `base_timestamp + k * sample_period`. Post-fire analysis reconstructs per-sample
absolute timestamps without storing one per sample.

### OpenC3 packet definition (example — pressure, N=10, 8 channels)

```ruby
PACKET 'PRESSURE' do
  APPEND_ITEM 'BOARD_ID'       8  UINT
  APPEND_ITEM 'SEQ'           32  UINT
  APPEND_ITEM 'BASE_TS'       64  UINT   # ns since PTP epoch
  APPEND_ITEM 'SAMPLE_PERIOD' 32  UINT   # ns
  APPEND_ITEM 'N_SAMPLES'      8  UINT

  # 10 samples × 8 channels × 4 bytes = 320 bytes of payload
  10.times do |k|
    8.times do |ch|
      APPEND_ITEM "S#{k}_CH#{ch}" 32 INT
    end
  end
end
```

For display in OpenC3, reference `S0_CH0` through `S0_CH7` (first sample of each batch)
to keep the screen update rate at the packet rate rather than the sample rate.

### Post-fire analysis

Analysis scripts receive batched packets and flatten them before processing:

```python
# Pseudocode — expand batched packets into a flat sample stream
samples = []
for pkt in packets:
    for k in range(pkt.n_samples):
        t = pkt.base_ts + k * pkt.sample_period   # absolute ns
        row = [t] + [pkt[f"S{k}_CH{ch}"] for ch in range(8)]
        samples.append(row)
df = pd.DataFrame(samples, columns=["timestamp_ns", *channel_names])
```

This is the one extra step compared to non-batched data, and it is trivial. The
timestamps produced are accurate to the PTP clock precision (~1 μs with HW timestamps
on the server).

---

## Open Questions

- **Batch size tuning:** N=10 is a starting point. The right value balances latency
  (larger N = older data in each packet) against CPU load. At 400 SPS, N=10 gives 25 ms
  latency from sample to packet transmission — fine for post-fire analysis, possibly
  marginal for real-time display. N=4 (10 ms latency) is a reasonable alternative.

- **OpenC3 version:** OpenC3 v5+ decommutation performance has not been benchmarked
  against unbatched 400 pkt/s. If it handles it without notable CPU impact, batching
  is still preferred for timestamp cleanliness but is no longer required for throughput.
  Test before committing to the packet format.

- **Sequence number gaps:** If a packet is dropped, `sequence_num` gaps reveal it.
  N samples are lost together. With N=10 and 400 SPS this is 25 ms of lost data per
  dropped packet — acceptable given Ethernet's very low loss rate on a local network.
