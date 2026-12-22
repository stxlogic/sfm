# SFM vs. Nautilus CPU and memory benchmark

Both runners print each trial and save it to a timestamped JSONL file in `benchmark/results/`. Git ignores these files. Record comparisons here with the date, build, workload and trial count.

## Wayland scrolling measurements

The Wayland runner tests 999, 1,000 and 10,000 files by default, with a separate JSONL file per size. Use `--files 1000` for the original size. For a single pass on the local release build run

```sh
dbus-run-session -- python3 benchmark/sfm-nautilus-wayland-bench.py --sfm src-tauri/target/release/sfm --trials 1
```

After CPU and memory sampling, the runner uses labwc's wlr-screencopy protocol on its private output. Five isolated wheel steps measure milliseconds until the first observed change in the central 600 × 400 pixel region. No response within 500 ms counts as a missed input. A separate four-second pass sends one wheel step per capture and reverses every 60 steps.

The `motion` record reports changed captures per second, the 95th and 99th percentile gaps between changes, the percentage above 33.3 ms and the count above 50 ms. Intervals include the initial response and any final unchanged period. Check capture frequency, maximum capture gap and wheel count alongside these figures. Capture overhead and sampling delays can affect both input rate and observed gaps. Pixel changes estimate visible motion, not application frame submissions or physical display latency. These measurements cannot identify DOM mutations.

For a small SFM grid comparison, append `--files 60 --themes obsidian smoked-glass slate` in place of any existing file count. Selecting themes skips Nautilus. For 60 or fewer files the CPU phase uses one wheel step per burst and the motion phase reverses every four steps. Compare results only with matching workloads.

## Installed applications, December 14, 2026

SFM 0.1.3 used XWayland and Nautilus 50.2.2 used native Wayland on an Intel Core i9-14900HX with labwc 0.9.3, XWayland 24.1.10 and a 1100 × 750 headless Pixman output. Each view used four trials per app, alternating which app launched first. The runner used fresh app profiles and the same 1,000 text files for both apps in each view. Both had three seconds to settle, six seconds idle and six seconds of scrolling. Each scrolling phase sent 96 wheel steps, reversing direction every 24 steps.

### App and display processes

| View | Application | Idle CPU | Scrolling CPU | Idle PSS (MiB) | Scrolling PSS (MiB) |
| --- | --- | ---: | ---: | ---: | ---: |
| Default grid | SFM | 0.3% | 59.2% | 303.9 | 325.9 |
| Default grid | Nautilus | 6.5% | 117.8% | 334.3 | 369.7 |
| List | SFM | 0.3% | 57.5% | 303.6 | 320.1 |
| List | Nautilus | 6.2% | 63.2% | 334.2 | 371.9 |

CPU is a percentage of one logical core. Each value is the median of four trial results. The runner sums PSS across the app process group and labwc at each sample, adding XWayland for SFM. It then takes the median of those sums within the phase. This accounts for display work in this private session. An existing desktop may already run these processes, so the totals do not predict incremental memory use there.

Scrolling CPU including display processes ranged from 57.09% to 59.43% for SFM and 114.66% to 132.81% for Nautilus in the default grids. In list view the four SFM readings were 63.07%, 57.29%, 54.97% and 57.63%. Nautilus recorded 49.03%, 49.31%, 77.05% and 79.72%. Each app used less CPU in two of the four list comparisons.

### App process groups alone

| View | Application | Idle CPU | Scrolling CPU | Idle PSS (MiB) | Scrolling PSS (MiB) |
| --- | --- | ---: | ---: | ---: | ---: |
| Default grid | SFM | 0.2% | 50.3% | 230.6 | 246.8 |
| Default grid | Nautilus | 6.3% | 117.5% | 316.0 | 351.3 |
| List | SFM | 0.3% | 50.3% | 229.0 | 240.2 |
| List | Nautilus | 6.1% | 62.9% | 314.9 | 352.6 |

SFM's process group includes its WebKit helpers. Both tables exclude separately launched services, such as desktop portals and filesystem providers. The sampler reads process counters every 250 ms. Short-lived processes between samples can be missed. Neither table measures GPU utilization, frame pacing or responsiveness. The private session reported desktop-service warnings, so idle figures should be treated as specific to this setup.

### What the scrolling comparison covers

The default SFM grid included metadata and showed three columns. Nautilus showed eight columns. Separate screenshots before and after 24 downward wheel steps showed files around 63 and 160, respectively. The list comparison used filename sorting, 24-pixel SFM icons and Nautilus small rows. The same untimed check in list view advanced about 55 rows in SFM and 60 in Nautilus. The comparison holds wheel input and time constant. It cannot establish equal rendering work or a general performance ranking.

Run both commands in the [Linux benchmark instructions](../README.md#linux-benchmark). The standard output fields are app-only. The `with_display` fields include the display processes.

## Earlier app-only XWayland comparisons, December 2026

SFM used XWayland and Nautilus used native Wayland. Each row gives the median of three trials with 1,000 text files. CPU is a percentage of one logical core. Memory is PSS in MiB. Peak PSS is the median of the three scrolling peaks.

| Date | Comparison | App | Idle CPU | Scroll CPU | Idle PSS | Scroll PSS | Peak PSS |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| Dec 14 | Dev | SFM `9f12ace` | 0.17% | 37.07% | 229.5 | 247.4 | 251.0 |
| Dec 14 | Dev | Nautilus 50.2.2 | 4.16% | 113.91% | 300.2 | 346.0 | 348.5 |
| Dec 13 | Dev | SFM | 1.33% | 34.87% | 267.5 | 219.3 | 274.9 |
| Dec 13 | Dev | Nautilus | 3.82% | 99.35% | 197.4 | 218.7 | 218.7 |
| Dec 13 | Installed | SFM | 1.83% | 34.98% | 258.0 | 210.4 | 267.9 |
| Dec 13 | Installed | Nautilus | 3.82% | 86.07% | 196.2 | 217.7 | 217.7 |

The earlier December 14 comparison used a development binary and counted only app process groups. Its grid layouts moved different numbers of files per wheel step. These rows are historical measurements of input cost and cannot establish a speed advantage or a regression across builds.

In a separate December 13 dev comparison with three trials per setting, SFM scrolling CPU was 41.17% with the WebKit sandbox enabled and 41.18% with it disabled. Scrolling PSS was 217.8 and 216.5 MiB, respectively.

## X11 results from December 11, 2026

Tested the installed Linux binaries, SFM 0.1.3 and Nautilus 50.2.2 (Ubuntu package `1:50.2.2-0ubuntu0.2`), on an Intel Core i7-10750H. Each app opened the same temporary folder of 1,000 text files, with a fresh profile and a 1100 × 750 window in Xvfb.

| Median across three runs | SFM | Nautilus |
| --- | ---: | ---: |
| Idle memory (MiB PSS) | 149.4 | 175.1 |
| Scrolling memory (MiB PSS) | 164.3 | 198.4 |
| Idle CPU (% of one logical core) | 0.00 | 0.00 |
| Scrolling CPU (% of one logical core) | 54.45 | 79.93 |

SFM used 14.7% less memory at idle, 17.2% less memory while scrolling, and 31.9% less CPU while scrolling in this workload.

| Trial | App | Idle CPU (%) | Idle PSS (MiB) | Peak idle PSS (MiB) | Scroll CPU (%) | Scroll PSS (MiB) | Peak scroll PSS (MiB) | Processes |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | SFM | 0.17 | 149.4 | 149.4 | 66.90 | 164.2 | 171.8 | 9 |
| 1 | Nautilus | 0.00 | 174.8 | 174.8 | 79.42 | 197.6 | 197.7 | 1 |
| 2 | Nautilus | 0.00 | 175.1 | 175.1 | 79.93 | 202.8 | 202.8 | 1 |
| 2 | SFM | 0.00 | 149.4 | 149.6 | 54.45 | 164.8 | 172.1 | 9 |
| 3 | SFM | 0.00 | 150.2 | 150.2 | 54.29 | 164.3 | 173.4 | 9 |
| 3 | Nautilus | 0.00 | 175.6 | 175.6 | 80.92 | 198.4 | 198.5 | 1 |

## Historical native Wayland results from December 11, 2026

One trial per app with the same installed binaries and 1,000-file fixture, using labwc 0.9.3 with its headless Pixman renderer.

| Metric | SFM | Nautilus |
| --- | ---: | ---: |
| Idle CPU (% of one logical core) | 0.50 | 3.66 |
| Idle memory (MiB PSS) | 227.2 | 190.3 |
| Peak idle memory (MiB PSS) | 227.4 | 190.3 |
| Scrolling CPU (% of one logical core) | 85.82 | 87.57 |
| Scrolling memory (MiB PSS) | 245.9 | 210.2 |
| Peak scrolling memory (MiB PSS) | 255.5 | 210.2 |
| Processes sampled | 9 | 1 |

The Wayland trial used a different compositor and rendering path from the X11 trials. The “idle” sample begins three seconds after the window is detected, so it can include remaining startup work.

## Xwayland results from December 11, 2026

One trial per app under the same headless labwc setup. SFM ran through Xwayland, and Nautilus ran as a native Wayland client.

| Metric | SFM (Xwayland) | Nautilus (Wayland) |
| --- | ---: | ---: |
| Idle CPU (% of one logical core) | 3.80 | 3.82 |
| Idle memory (MiB PSS) | 220.6 | 189.3 |
| Peak idle memory (MiB PSS) | 225.6 | 190.2 |
| Scrolling CPU (% of one logical core) | 44.20 | 85.91 |
| Scrolling memory (MiB PSS) | 164.3 | 210.0 |
| Peak scrolling memory (MiB PSS) | 248.2 | 210.0 |
| Processes sampled | 10 | 1 |

## Run on XWayland

Use the installed apps, Python 3, `Xwayland`, `xdotool`, `labwc`, `wlr-randr`, and `dbus-run-session`. Run from the repository root:

```bash
dbus-run-session -- python3 benchmark/sfm-nautilus-wayland-bench.py
```

The [Wayland runner](sfm-nautilus-wayland-bench.py) defaults to three trials per app. Pass `--trials 1` for one trial per app. Use `--sfm src-tauri/target/debug/sfm` to compare an existing development build instead of the installed SFM. It starts a private headless compositor with Pixman rendering, maximizes each window on a 1100 × 750 output, and injects wheel events through a Wayland virtual pointer. The app-only fields use the same sampling intervals and accounting as the X11 runner. The additional `with_display` fields include the private compositor and, for SFM, its XWayland server. Separately launched desktop services are outside both measurements.

This mode selects GTK's X11 backend for SFM and checks that its window is visible to an X11 client. Nautilus uses native Wayland, and both apps receive the same virtual-pointer input. Pass `--view list` to use list layouts in both apps. This requires `gsettings` and the Nautilus schemas. Settings are written only in temporary profiles.

## Reproduce on X11

Use a Linux host with `/usr/bin/sfm`, `/usr/bin/nautilus`, Python 3, `xdotool`, `Xvfb`, `xvfb-run`, `xauth`, and `dbus-run-session`. Run as a regular desktop user with access to `/proc/<pid>/smaps_rollup` for the benchmark processes. Record the installed versions with `dpkg-query -W sfm nautilus` on Debian or Ubuntu.

Run the [benchmark script](sfm-nautilus-bench.py) from the repository root:

```bash
xvfb-run -a -s '-screen 0 1280x900x24' dbus-run-session -- \
  python3 benchmark/sfm-nautilus-bench.py
```

The script alternates launch order, waits three seconds after resizing the visible window, then samples idle and scrolling for six seconds each. During scrolling it injects four wheel steps every quarter second and reverses direction after each batch of six. For each phase it outputs average CPU, median and peak PSS, and the maximum number of sampled processes. Take the median of the three trial values for each app and metric to reproduce the summary.

CPU comes from user and system ticks in `/proc/<pid>/stat`. Memory comes from PSS in `/proc/<pid>/smaps_rollup`, which apportions shared pages. Totals cover the app's process group, including SFM's WebKit helpers. The X server and separately launched desktop services are outside the measurement. The benchmark uses virtual X11, so results can differ on a normal Wayland desktop. The script records window titles when windows first appear. Nautilus may still show “Loading…” at that point. The settle time precedes the timed phases.

## Media preview benchmark

On December 13, 2026, the Linux debug build at `58a9bc7` and the updated two-worker build each ran three times under XWayland. A temporary version of the Wayland runner used SFM alone, the debug executable, and 1,000 PNGs in place of text files. The fixture used a 1024 × 768 blue-to-red gradient with a distinct four-byte big-endian index appended to each file. Each build started with an empty cache and retained it between launches. Other profile directories were fresh for each launch. Output size, compositor, settling time, sampling and wheel input followed the Wayland procedure above.

| Metric | Baseline | Updated |
| --- | ---: | ---: |
| First scroll CPU, % of one core | 61.33 | 62.31 |
| Second scroll CPU | 60.77 | 42.55 |
| Third scroll CPU | 70.47 | 43.38 |
| Median idle PSS, MiB | 228.1 | 219.7 |
| Median scrolling PSS, MiB | 244.6 | 255.5 |
| Highest scrolling PSS, MiB | 256.1 | 274.7 |

The updated build created 86 cache entries over the visible and prefetched portion of the folder. The median scrolling CPU fell 29.3% across all three launches. The first launch showed no CPU saving. The process group includes decoder helpers, which raised median scrolling memory by 10.9 MiB. This fixture measures repeat scrolling over small, easily compressed images. Large photographs, videos and network reads may behave differently.

A separate December 13 process check on dev build `38690da19c87` observed no preview workers in three text-folder runs. The cold and warm PNG runs each peaked at two concurrent workers. The last worker exited about one second after scrolling stopped in both runs.
