import json, os, pathlib, signal, statistics, subprocess, sys, tempfile, time

def result_writer(backend):
    directory = pathlib.Path(__file__).resolve().parent / 'results'
    directory.mkdir(exist_ok=True)
    stamp = time.strftime('%Y-%m-%d-%H%M%S')
    path = directory / f'{backend}-{stamp}-{os.getpid()}.jsonl'
    path.touch(exist_ok=False)
    print(f'Benchmark output: {path}', file=sys.stderr)

    def record(**sample):
        line = json.dumps(sample)
        with path.open('a', encoding='utf-8') as output:
            print(line, file=output)
        print(line, flush=True)

    return record


def sample(group, display_pids=()):
    result = {}
    for path in pathlib.Path('/proc').glob('[0-9]*/stat'):
        try:
            fields = path.read_text().rsplit(')', 1)[1].split()
            if int(fields[2]) != group and int(path.parent.name) not in display_pids:
                continue
            rollup = (path.parent / 'smaps_rollup').read_text().splitlines()
            pss = next(int(line.split()[1]) for line in rollup if line.startswith('Pss:'))
            result[int(path.parent.name)] = (int(fields[11]) + int(fields[12]), pss)
        except (OSError, ProcessLookupError, StopIteration):
            continue
    return result

def phase(group, wheel=None, display_pids=()):
    cpu, display_cpu = 0, 0
    mem, combined_mem, count = [], [], []
    start = time.monotonic()
    previous = sample(group, display_pids)
    for index in range(24):
        if wheel:
            wheel(1 if index % 12 < 6 else -1)
        time.sleep(max(0, start + (index + 1) * .25 - time.monotonic()))
        current = sample(group, display_pids)
        if group not in current or not all(pid in current for pid in display_pids):
            raise RuntimeError('Lost the app or display process during sampling')
        app_pss = 0
        for pid, (ticks, pss) in current.items():
            delta = ticks - previous.get(pid, (0, 0))[0]
            if pid in display_pids:
                display_cpu += delta
            else:
                cpu += delta
                app_pss += pss
        mem.append(app_pss / 1024)
        combined_mem.append(sum(value[1] for value in current.values()) / 1024)
        count.append(len(current) - len(display_pids))
        previous = current
    elapsed = time.monotonic() - start
    scale = 100 / os.sysconf('SC_CLK_TCK') / elapsed
    result = dict(cpu_pct_of_one_core=round(cpu * scale, 2),
                  pss_mib=round(statistics.median(mem), 1), peak_pss_mib=round(max(mem), 1),
                  processes=max(count), seconds=round(elapsed, 3))
    if display_pids:
        result['with_display'] = dict(cpu_pct_of_one_core=round((cpu + display_cpu) * scale, 2),
                                      pss_mib=round(statistics.median(combined_mem), 1))
    return result


if __name__ == "__main__":
    record = result_writer("x11")
    with tempfile.TemporaryDirectory(prefix='sfm-nautilus-') as root:
        root = pathlib.Path(root)
        home = root / 'home'
        home.mkdir()
        for number in range(1000):
            (home / f'file-{number:04d}.txt').write_text('Benchmark fixture\n')
        for trial in range(3):
            apps = ['sfm', 'nautilus'] if trial % 2 == 0 else ['nautilus', 'sfm']
            for app in apps:
                profile = root / f'{app}-{trial}'
                profile.mkdir()
                runtime = profile / 'runtime'
                runtime.mkdir(mode=0o700)
                env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(profile / 'config'),
                           XDG_DATA_HOME=str(profile / 'data'), XDG_CACHE_HOME=str(profile / 'cache'),
                           XDG_STATE_HOME=str(profile / 'state'), XDG_RUNTIME_DIR=str(runtime),
                           GSETTINGS_BACKEND='memory', GDK_BACKEND='x11', GTK_USE_PORTAL='0',
                           NO_AT_BRIDGE='1', GTK_A11Y='none')
                env.pop('WAYLAND_DISPLAY', None)
                app_args = ['/usr/bin/' + app]
                if app == 'nautilus':
                    app_args.extend(['--new-window', str(home)])
                with (profile / 'log').open('w+') as log:
                    proc = subprocess.Popen(app_args, env=env, stdout=log, stderr=log, start_new_session=True)
                    try:
                        for _ in range(100):
                            windows = subprocess.run(['xdotool', 'search', '--onlyvisible', '--pid', str(proc.pid)], env=env, capture_output=True, text=True).stdout.split()
                            if windows:
                                break
                            if proc.poll() is not None:
                                break
                            time.sleep(.1)
                        else:
                            windows = []
                        if not windows:
                            log.seek(0)
                            raise RuntimeError(f'{app} could not open a window: {log.read()}')
                        window = windows[-1]
                        subprocess.run(['xdotool', 'windowsize', window, '1100', '750', 'windowmove', window, '0', '0', 'mousemove', '--window', window, '800', '550'], env=env, check=True)
                        title = subprocess.check_output(['xdotool', 'getwindowname', window], env=env, text=True).strip()
                        time.sleep(3)
                        def wheel(direction):
                            subprocess.run(['xdotool', 'click', '--repeat', '4', '--delay', '30',
                                            '5' if direction > 0 else '4'], env=env, check=True)

                        idle = phase(proc.pid)
                        scroll = phase(proc.pid, wheel)
                        if not idle['processes'] or not scroll['processes']:
                            raise RuntimeError(f'Could not sample {app} processes')
                        record(app=app, trial=trial + 1, title=title, idle=idle, scroll=scroll)
                    finally:
                        try:
                            os.killpg(proc.pid, signal.SIGTERM)
                        except ProcessLookupError:
                            pass
                        proc.wait(timeout=10)
