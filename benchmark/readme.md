# SFM vs. Nautilus CPU and memory benchmark

Both runners print each trial and save it to a timestamped JSONL file in `benchmark/results/`. Git ignores these files. Record comparisons here with the date, build, workload and trial count.

## XWayland comparisons, December 2026

SFM used XWayland and Nautilus used native Wayland. Each row gives the median of three trials with 1,000 text files. CPU is a percentage of one logical core. Memory is PSS in MiB. Peak PSS is the median of the three scrolling peaks.

| Date | Comparison | App | Idle CPU | Scroll CPU | Idle PSS | Scroll PSS | Peak PSS |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| Dec 14 | Dev | SFM `9f12ace` | 0.17% | 37.07% | 229.5 | 247.4 | 251.0 |
| Dec 14 | Dev | Nautilus 50.2.2 | 4.16% | 113.91% | 300.2 | 346.0 | 348.5 |
| Dec 13 | Dev | SFM | 1.33% | 34.87% | 267.5 | 219.3 | 274.9 |
| Dec 13 | Dev | Nautilus | 3.82% | 99.35% | 197.4 | 218.7 | 218.7 |
| Dec 13 | Installed | SFM | 1.83% | 34.98% | 258.0 | 210.4 | 267.9 |
| Dec 13 | Installed | Nautilus | 3.82% | 86.07% | 196.2 | 217.7 | 217.7 |

On December 14, SFM used 67.5% less scrolling CPU and 28.5% less scrolling memory than Nautilus. Compared with the previous day's dev run, SFM used 6.3% more scrolling CPU and 12.8% more scrolling memory. Nautilus memory also varied substantially between sessions, so these measurements alone cannot establish a regression.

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

The [Wayland runner](sfm-nautilus-wayland-bench.py) defaults to three trials per app. Pass `--trials 1` for one trial per app. Use `--sfm src-tauri/target/debug/sfm` to compare an existing development build instead of the installed SFM. It starts a private headless compositor with Pixman rendering, maximizes each window on a 1100 × 750 output, and injects wheel events through a Wayland virtual pointer. It uses the same fixture, sampling intervals, and CPU and memory accounting as the X11 runner. The compositor and separately launched desktop services are outside the measurement.

This mode selects GTK's X11 backend for SFM and checks that its window is visible to an X11 client. Nautilus uses native Wayland, and both apps receive the same virtual-pointer input. The Xwayland server runs outside the measured app process groups.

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
