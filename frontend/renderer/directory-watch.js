/* A directory watch can cover several tabs. Reread once and patch each owned listing. */
function watchOpenDirectories({ listen, watch, list, tabs, apply, reportError, registerBeforeRead }) {
    const pending = new Map();
    const running = new Set();
    let subscribed = null;
    let watchKey = null;
    let stopped = false;
    let registration = Promise.resolve();

    function record(path, renames) {
        const changes = pending.get(path) || [];
        changes.push(...renames.slice(0, Math.max(0, 64 - changes.length)));
        pending.set(path, changes);
    }

    const snapshot = tab => (tab.search?.base || tab).entries;

    function run() {
        if (stopped) return;
        for (const [path, renames] of pending) {
            if (running.size >= 4) break;
            if (running.has(path)) continue;
            const targets = tabs(path).filter(tab => tab.status === 'ready')
                .map(tab => ({ tab, requestId: tab.requestId, entries: snapshot(tab) }));
            if (!targets.length) continue;
            pending.delete(path);
            running.add(path);
            const owns = ({ tab, requestId }) => !stopped && tabs(path).includes(tab)
                && tab.status === 'ready' && tab.requestId === requestId;
            void list(path).then(listing => {
                for (const target of targets) {
                    if (!owns(target)) continue;
                    if (snapshot(target.tab) !== target.entries) {
                        // An app operation changed this tab while the watcher read its snapshot.
                        record(path, renames);
                        continue;
                    }
                    apply(target.tab, listing, renames);
                }
            }).catch(error => {
                for (const target of targets.filter(owns)) reportError(target.tab, error);
            }).finally(() => {
                running.delete(path);
                run();
            });
        }
    }

    function sync() {
        if (stopped || !subscribed) return;
        const paths = [...new Set(tabs().map(tab => tab.path))].sort();
        const key = JSON.stringify(paths);
        if (key !== watchKey) {
            watchKey = key;
            const active = new Set(paths);
            for (const path of pending.keys()) if (!active.has(path)) pending.delete(path);
            if (registerBeforeRead) {
                registration = registration.then(() => !stopped && watch(paths)).catch(() => {});
            } else {
                void watch(paths).catch(() => {});
            }
        }
        run();
    }

    const listening = listen(change => {
        if (stopped || typeof change?.path !== 'string' || !tabs(change.path).length) return;
        record(change.path, Array.isArray(change.renames) ? change.renames : []);
        run();
    }).then(unlisten => {
        if (stopped) void unlisten().catch(() => {});
        else {
            subscribed = unlisten;
            sync();
        }
    }).catch(() => {});

    return {
        sync,
        beforeRead: registerBeforeRead ? async () => {
            await listening;
            sync();
            await registration;
        } : null,
        close() {
            stopped = true;
            pending.clear();
            void subscribed?.().catch(() => {});
            void registration.then(() => watch([])).catch(() => {});
        }
    };
}
