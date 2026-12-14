const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const fs = require('node:fs/promises');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const { setTimeout: delay } = require('node:timers/promises');
const { chromium } = require('playwright');
const { expect } = require('@playwright/test');

async function availablePort() {
    const server = net.createServer().listen(0, '127.0.0.1');
    await once(server, 'listening');
    const { port } = server.address();
    await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    return port;
}

async function connectToWebView(port, signal) {
    const url = `http://127.0.0.1:${port}`;
    const configuredTimeout = Number(process.env.SFM_SMOKE_STARTUP_TIMEOUT_MS);
    const timeout = Number.isFinite(configuredTimeout)
        ? Math.max(5000, Math.min(180000, configuredTimeout))
        : 60000;
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
        const response = await fetch(`${url}/json/version`, {
            signal: AbortSignal.any([signal, AbortSignal.timeout(1000)])
        }).catch(() => null);
        if (response?.ok) return chromium.connectOverCDP(url, { timeout: 10000 });
        await delay(200, undefined, { signal });
    }
    throw new Error('WebView2 did not expose its debugging endpoint');
}

async function exerciseExplorerDrag(page, appPid, card, destination) {
    const driver = spawn('powershell.exe', [
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
        path.join(__dirname, 'windows-explorer-drag.ps1'), '-AppPid', String(appPid),
        '-Destination', destination
    ], { stdio: ['pipe', 'pipe', 'inherit'] });
    const exited = once(driver, 'close');
    const output = readline.createInterface({ input: driver.stdout })[Symbol.asyncIterator]();
    try {
        assert.equal((await output.next()).value, 'READY', 'Explorer drag driver did not start');
        const point = await card.evaluate(element => {
            const bounds = element.getBoundingClientRect();
            return {
                x: Math.round((bounds.left + bounds.width / 2) * devicePixelRatio),
                y: Math.round((bounds.top + bounds.height / 2) * devicePixelRatio)
            };
        });
        driver.stdin.end(`${point.x} ${point.y}\n`);
        assert.equal((await exited)[0], 0, 'Native Explorer drag driver failed');
    } finally {
        driver.stdin.end();
        await exited;
    }
}

async function smoke() {
    assert.equal(process.platform, 'win32', 'Windows is required');
    const [executable, openFile] = process.argv.slice(2);
    assert(executable, 'Pass the executable from the isolated Windows smoke build');
    await fs.access(executable);
    const uncPath = /^\\\\[^\\]+\\[^\\]+/;
    const drivePath = /^[A-Za-z]:[\\/]/;
    const legacyRoot = process.env.SFM_SMOKE_SMB_ROOT;
    const uncRoot = process.env.SFM_SMOKE_SMB_UNC || (uncPath.test(legacyRoot) ? legacyRoot : undefined);
    const mappedRoot = process.env.SFM_SMOKE_SMB_MAPPED || (drivePath.test(legacyRoot) ? legacyRoot : undefined);
    if (legacyRoot) assert(uncPath.test(legacyRoot) || drivePath.test(legacyRoot), 'Use an absolute UNC or mapped-drive path');
    if (uncRoot) assert(uncPath.test(uncRoot), 'SFM_SMOKE_SMB_UNC must be a UNC path');
    if (mappedRoot) assert(drivePath.test(mappedRoot), 'SFM_SMOKE_SMB_MAPPED must be an absolute mapped-drive path');
    const requireFixtures = process.env.SFM_SMOKE_REQUIRE_FIXTURES === '1';
    if (requireFixtures) assert(uncRoot && mappedRoot, 'Required SMB fixtures are missing');
    const fixture = await fs.mkdtemp(path.join(os.tmpdir(), 'sfm-smoke-'));
    const sample = path.join(fixture, 'Hello Windows.txt');
    const shareFixtures = [];
    let app;
    let browser;
    const startup = new AbortController();
    async function launch(profile) {
        const port = await availablePort();
        let stdout = '';
        let stderr = '';
        const appendOutput = (current, chunk) => {
            const next = current + chunk.toString();
            return next.length > 16384 ? next.slice(-16384) : next;
        };
        app = spawn(path.resolve(executable), [], {
            env: {
                ...process.env,
                HOME: fixture,
                WEBVIEW2_USER_DATA_FOLDER: path.join(fixture, profile),
                WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}`
            },
            stdio: ['ignore', 'pipe', 'pipe']
        });
        app.stdout.on('data', chunk => { stdout = appendOutput(stdout, chunk); });
        app.stderr.on('data', chunk => { stderr = appendOutput(stderr, chunk); });
        const exited = once(app, 'exit').then(([code, signal]) => {
            throw new Error(`Tauri exited early (code=${code ?? 'null'}, signal=${signal ?? 'none'})`);
        });
        try {
            browser = await Promise.race([exited, connectToWebView(port, startup.signal)]);
        } catch (error) {
            const details = [
                `executable=${path.resolve(executable)}`,
                `pid=${app.pid ?? 'unknown'}`,
                `profile=${path.join(fixture, profile)}`,
                `debuggingPort=${port}`,
                `stdout=${stdout.trim() || '<empty>'}`,
                `stderr=${stderr.trim() || '<empty>'}`
            ].join('\n');
            throw new Error(`${error.message}\n${details}`, { cause: error });
        }
        const context = browser.contexts()[0];
        const page = context.pages()[0] || await context.waitForEvent('page', { timeout: 10000 });
        await page.getByRole('tab', { selected: true }).waitFor({ timeout: 15000 });
        return page;
    }
    async function navigate(page, folder) {
        await page.keyboard.press('Control+l');
        await page.locator('.location').fill(folder);
        await page.locator('.location').press('Enter');
        await expect(page.getByRole('tab', { name: folder, exact: true, selected: true })).toBeVisible();
        await expect(page.locator('.main')).toHaveAttribute('aria-busy', 'false');
    }
    try {
        await fs.writeFile(sample, 'SFM Windows smoke test\n');
        await fs.mkdir(path.join(fixture, 'Templates'));
        await fs.writeFile(path.join(fixture, 'Templates', 'Note.txt'), 'Sample template');
        const timeout = delay(uncRoot && mappedRoot ? 240000 : 120000, undefined, { signal: startup.signal }).then(() => {
            throw new Error('Windows smoke test timed out');
        });
        await Promise.race([timeout, (async () => {
            const page = await launch('webview');
            await navigate(page, fixture);
            const invoke = (command, args) => page.evaluate(({ command, args }) => {
                return window.sfmBridge.invoke(command, args);
            }, { command, args });
            const runJob = (command, args) => page.evaluate(({ command, args }) => new Promise((resolve, reject) => {
                const progress = window.sfmBridge.channel(event => {
                    if (event.phase === 'finished') resolve(event.result);
                    if (event.phase === 'failed') reject(new Error(event.message));
                });
                window.sfmBridge.invoke(command, { ...args, progress }).catch(reject);
            }), { command, args });
            const transfer = args => runJob('start_copy', args);

            const previewPath = path.join(fixture, 'Templates', 'Preview.png');
            await fs.copyFile(path.join(__dirname, '../frontend/renderer/icons/file.png'), previewPath);
            const thumbnail = id => invoke('image_preview', { path: previewPath, id });
            const firstPreview = await thumbnail(900001);
            assert.match(firstPreview, /^data:image\/png;base64,/);
            assert.equal(await thumbnail(900002), firstPreview);
            await fs.writeFile(previewPath, 'invalid PNG');
            assert.equal(await thumbnail(900003), null);
            await fs.unlink(previewPath);

            const svgPath = path.join(fixture, 'Templates', 'Preview.svg');
            const drawing = '<svg xmlns="http://www.w3.org/2000/svg"><circle r="10"/></svg>';
            await fs.writeFile(svgPath, drawing);
            assert.equal(await invoke('image_preview', { path: svgPath, id: 900004 }),
                'data:image/svg+xml;base64,' + Buffer.from(drawing).toString('base64'));
            await fs.writeFile(svgPath, '<svg>' + '<g/>'.repeat(4096) + '</svg>');
            assert.equal(await invoke('image_preview', { path: svgPath, id: 900005 }), null);
            await fs.unlink(svgPath);

            const listing = await invoke('list_directory', { path: fixture });
            assert(listing.entries.some(entry => entry.name === 'Hello Windows.txt'));
            assert.equal(await invoke('recent_supported'), true);
            const remote = '\\\\offline.invalid\\share\\Report.txt';
            const local = path.join(fixture, 'Hello Windows.txt');
            const dashboard = await invoke('list_dashboard', {
                workspacePaths: [remote, local, remote.toLowerCase()]
            });
            assert(dashboard.entries.some(entry => entry.path === local));
            assert.deepEqual(dashboard.deferred.filter(item => item.path.toLowerCase() === remote.toLowerCase()),
                [{ path: remote, uri: remote }]);
            const created = await invoke('create_folder', { parent: fixture });
            assert((await fs.stat(created.path)).isDirectory());
            const renamed = await invoke('rename_entry', {
                parent: fixture,
                sourceName: path.basename(created.path),
                newName: 'Renamed folder'
            });
            assert.equal(renamed.path, path.join(fixture, 'Renamed folder'));
            assert((await fs.stat(renamed.path)).isDirectory());
            const templates = await invoke('list_document_templates');
            assert.deepEqual(templates.names, ['Note.txt']);
            for (const expectedName of ['Note.txt', 'Note (Copy 1).txt', 'Note (Copy 2).txt']) {
                const document = await invoke('create_document', { parent: renamed.path, name: 'Note.txt' });
                assert.equal(path.basename(document.path), expectedName);
                assert.equal(await fs.readFile(document.path, 'utf8'), 'Sample template');
            }
            async function exerciseTransfers(destination) {
                const listing = await invoke('list_directory', { path: destination });
                assert.deepEqual(listing.entries, []);
                const conflictPath = path.join(destination, path.basename(sample));
                await fs.writeFile(conflictPath, 'Original destination');
                const staleConflict = await transfer({ sources: [sample], destination });
                assert.equal(staleConflict.conflicts.length, 1);
                await fs.writeFile(conflictPath, 'Changed original destination');
                const stale = await transfer({ sources: [sample], destination, overwrites: staleConflict.conflicts });
                assert.equal(stale.completed.length, 0);
                assert.equal(await fs.readFile(conflictPath, 'utf8'), 'Changed original destination');
                const conflicts = await transfer({ sources: [sample], destination });
                assert.equal(conflicts.conflicts.length, 1);
                const overwrite = await transfer({ sources: [sample], destination, overwrites: conflicts.conflicts });
                assert.deepEqual(overwrite.failures, []);
                assert.equal(await fs.readFile(conflictPath, 'utf8'), 'SFM Windows smoke test\n');
                assert.deepEqual((await fs.readdir(destination)).filter(name => name.startsWith('.sfm-overwrite-')), []);
                const copy = await transfer({ sources: [renamed.path], destination });
                assert.deepEqual(copy.failures, []);
                assert.equal(await fs.readFile(path.join(destination, 'Renamed folder', 'Note.txt'), 'utf8'), 'Sample template');
                const copyPath = path.join(destination, 'Renamed folder');
                await fs.writeFile(path.join(copyPath, 'Destination only.txt'), 'Keep this child');
                for (const moveSources of [false, true]) {
                    const conflict = await transfer({ sources: [renamed.path], destination, moveSources });
                    assert.deepEqual(conflict.completed, []);
                    assert(conflict.conflicts.length || conflict.failures.length);
                    assert.equal(await fs.readFile(path.join(copyPath, 'Destination only.txt'), 'utf8'), 'Keep this child');
                    assert.equal(await fs.readFile(path.join(renamed.path, 'Note.txt'), 'utf8'), 'Sample template');
                }

                await fs.writeFile(path.join(renamed.path, 'New.txt'), 'New child');
                const merge = await transfer({ sources: [renamed.path], destination });
                assert.equal(merge.conflicts.length, 1);
                assert.equal(merge.conflicts[0].merge.length, 3);
                assert.equal(merge.conflicts[0].merge[0].replace, false);
                const merged = await transfer({ sources: [renamed.path], destination, overwrites: merge.conflicts });
                assert.deepEqual(merged.failures, []);
                assert.equal(await fs.readFile(path.join(copyPath, 'New.txt'), 'utf8'), 'New child');
                assert.equal(await fs.readFile(path.join(copyPath, 'Destination only.txt'), 'utf8'), 'Keep this child');

                await fs.unlink(path.join(renamed.path, 'New.txt'));
                const renamedCopy = await invoke('rename_entry', {
                    parent: destination, sourceName: 'Renamed folder', newName: 'Copied folder'
                });
                assert.equal(renamedCopy.path, path.join(destination, 'Copied folder'));
                await assert.rejects(fs.stat(copyPath), { code: 'ENOENT' });
                await assert.rejects(invoke('rename_entry', {
                    parent: destination, sourceName: 'Copied folder', newName: path.basename(sample)
                }));
                assert.equal(await fs.readFile(conflictPath, 'utf8'), 'SFM Windows smoke test\n');
                assert.equal(await fs.readFile(path.join(renamedCopy.path, 'Note.txt'), 'utf8'), 'Sample template');
                const zip = await transfer({ sources: [sample], destination, archive: 'compress' });
                assert.deepEqual(zip.failures, []);
                const extraction = await transfer({ sources: zip.completed, destination, archive: 'extract' });
                assert.deepEqual(extraction.failures, []);
                assert.equal(await fs.readFile(path.join(extraction.completed[0], 'Hello Windows.txt'), 'utf8'), 'SFM Windows smoke test\n');
                const zipConflict = await transfer({ sources: [sample], destination, archive: 'compress' });
                assert.equal(zipConflict.conflicts.length, 1);
                const zipOverwrite = await transfer({ sources: [sample], destination, archive: 'compress', overwrites: zipConflict.conflicts });
                assert.deepEqual(zipOverwrite.failures, []);
                const tarDestination = path.join(destination, 'Tar');
                await fs.mkdir(tarDestination);
                const tar = await transfer({ sources: [sample], destination: tarDestination, archive: 'compress-tar-xz' });
                const untar = await transfer({ sources: tar.completed, destination: tarDestination, archive: 'extract' });
                assert.deepEqual(untar.failures, []);
                assert.equal(await fs.readFile(path.join(untar.completed[0], path.basename(sample)), 'utf8'), 'SFM Windows smoke test\n');
                const removed = await runJob('start_delete', { parent: destination, names: ['Copied folder'] });
                assert.deepEqual(removed.failures, []);
                assert.deepEqual(removed.completed, ['Copied folder']);
                assert.equal(removed.removed, 6);
                await assert.rejects(fs.stat(renamedCopy.path), { code: 'ENOENT' });
                assert.equal(await fs.readFile(path.join(renamed.path, 'Note.txt'), 'utf8'), 'Sample template');
            }
            const destination = path.join(fixture, 'Destination');
            await fs.mkdir(destination);
            await exerciseTransfers(destination);
            const linkedFolder = path.join(destination, 'Contains junction');
            await fs.mkdir(linkedFolder);
            const junction = path.join(linkedFolder, 'junction');
            await fs.symlink(renamed.path, junction, 'junction');
            const links = await invoke('list_directory', { path: linkedFolder });
            assert(links.entries.some(entry => entry.path === junction && entry.isDirectory));
            const linkedContents = await invoke('list_directory', { path: junction });
            assert(linkedContents.entries.some(entry => entry.name === 'Note.txt'));
            const beforeEdit = await invoke('entry_properties', { path: renamed.path });
            await assert.rejects(invoke('edit_windows_permissions', { path: junction }), /reparse points/);
            const afterEdit = await invoke('entry_properties', { path: renamed.path });
            assert.deepEqual(afterEdit.windowsAccess, beforeEdit.windowsAccess);
            const guarded = await runJob('start_delete', { parent: destination, names: ['Contains junction'] });
            assert.equal(guarded.removed, 0);
            assert.match(guarded.failures[0].message, /reparse points/);
            assert.equal(await fs.readFile(path.join(renamed.path, 'Note.txt'), 'utf8'), 'Sample template');
            async function exerciseMove(source, destination) {
                const name = 'Move fixture.txt';
                const entry = path.join(source, name);
                const target = path.join(destination, name);
                await fs.writeFile(entry, 'Move fixture');
                await fs.writeFile(target, 'Keep this destination');
                const conflict = await transfer({ sources: [entry], destination, moveSources: true });
                assert.equal(conflict.conflicts.length, 1);
                assert.equal(await fs.readFile(entry, 'utf8'), 'Move fixture');
                assert.equal(await fs.readFile(target, 'utf8'), 'Keep this destination');
                await fs.unlink(target);
                const moved = await transfer({ sources: [entry], destination, moveSources: true });
                assert.deepEqual(moved.failures, []);
                assert.equal(moved.movedSources.length, 1);
                assert.equal(await fs.readFile(target, 'utf8'), 'Move fixture');
                await assert.rejects(fs.stat(entry), { code: 'ENOENT' });
                await fs.unlink(target);
            }
            await exerciseMove(fixture, destination);
            const recycled = [path.join(fixture, 'Recycle.txt'), path.join(fixture, 'Recycle folder')];
            await fs.writeFile(recycled[0], 'original');
            await fs.mkdir(recycled[1]);
            const child = path.join(recycled[1], 'child');
            await fs.writeFile(child, 'nested');
            const undo = () => invoke('trash_action', { paths: [], undo: true });
            const trashed = await invoke('trash_action', { paths: recycled, undo: false });
            assert.deepEqual(trashed.errors, []);
            assert.deepEqual(trashed.completed, recycled);
            await fs.writeFile(recycled[0], 'occupied', { flag: 'wx' });
            await fs.mkdir(recycled[1]);
            await fs.writeFile(child, 'occupied');
            const blocked = await undo();
            assert.equal(blocked.canUndo, true);
            assert.equal(blocked.errors.length, 2);
            assert.deepEqual(blocked.completed, []);
            assert.equal(await fs.readFile(recycled[0], 'utf8'), 'occupied');
            assert.equal(await fs.readFile(child, 'utf8'), 'occupied');
            for (const name of recycled) await fs.rename(name, name + '.other');
            const undoResult = await undo();
            assert.deepEqual(undoResult.errors, []);
            assert.deepEqual(undoResult.completed, recycled);
            assert.equal(await fs.readFile(recycled[0], 'utf8'), 'original');
            assert.equal(await fs.readFile(child, 'utf8'), 'nested');
            console.log('Local file-operation cases passed');
            for (const [kind, root] of [['UNC', uncRoot], ['mapped drive', mappedRoot]]) {
                if (!root) {
                    console.log(`SMB ${kind} cases skipped (fixture root omitted)`);
                    continue;
                }
                const shareFixture = await fs.mkdtemp(path.join(root, 'sfm-smoke-'));
                shareFixtures.push(shareFixture);
                await exerciseTransfers(shareFixture);
                await exerciseMove(fixture, shareFixture);
                await exerciseMove(shareFixture, fixture);
                console.log(`SMB ${kind} file-operation cases passed`);
            }
            const properties = await invoke('entry_properties', { path: sample });
            assert.equal(properties.windowsAccess.read, true);
            assert.equal(properties.windowsAccess.write, true);
            const associated = await invoke('open_with', { path: sample });
            assert(Array.isArray(associated) && associated.every(app => app.id && app.name));
            await assert.rejects(invoke('open_entry', { path: renamed.path }), /Only regular files/);
            await navigate(page, fixture);
            const sampleCard = page.getByRole('button', { name: 'Hello Windows.txt', exact: true });
            await expect(sampleCard).toBeVisible();
            if (requireFixtures) {
                const explorerDrop = path.join(fixture, 'Explorer drop');
                await fs.mkdir(explorerDrop);
                await exerciseExplorerDrag(page, app.pid, sampleCard.locator('.tauri-entry-icon'), explorerDrop);
                await expect.poll(() => fs.readFile(path.join(explorerDrop, path.basename(sample)), 'utf8')
                    .catch(error => { if (error.code !== 'ENOENT') throw error; })).toBe(await fs.readFile(sample, 'utf8'));
                assert.equal(await fs.readFile(sample, 'utf8'), 'SFM Windows smoke test\n');
                console.log('SFM-to-Explorer native drag copied the file and preserved the source');
            }
            const listView = page.getByRole('button', { name: 'List View', exact: true });
            if (await listView.isVisible()) await listView.click();
            const header = page.locator('.tauri-list-header').first();
            const sizeHeading = header.locator('[data-column="size"]');
            const modifiedHeading = header.locator('[data-column="mtime"]');
            await expect(sizeHeading).toBeVisible();
            await expect(modifiedHeading).toBeVisible();
            const headers = header.locator('[data-column]');
            const order = await headers.evaluateAll(cells => cells.map(cell => cell.dataset.column));
            const before = order.indexOf('size') > order.indexOf('mtime');
            const [size] = order.splice(order.indexOf('size'), 1);
            const target = order.indexOf('mtime') + Number(!before);
            order.splice(target, 0, size);
            const bounds = await modifiedHeading.boundingBox();
            await sizeHeading.hover();
            await page.mouse.down();
            const x = bounds.x + bounds.width * (before ? 0.25 : 0.75);
            const y = bounds.y + bounds.height / 2;
            await page.mouse.move(x, y, { steps: 8 });
            await page.mouse.move(x + 1, y);
            await page.mouse.up();
            await expect.poll(() => headers.evaluateAll(cells => cells.map(cell => cell.dataset.column))).toEqual(order);
            await expect.poll(() => sampleCard.locator('[data-column]').evaluateAll(cells =>
                cells.map(cell => cell.dataset.column))).toEqual(order.slice(1));
            // Starting an Explorer drag may already have selected the sample.
            if (await sampleCard.getAttribute('aria-pressed') !== 'true') {
                await sampleCard.click({ modifiers: ['Control'], timeout: 5000 });
            }
            await expect(sampleCard).toHaveAttribute('aria-pressed', 'true');
            await page.locator('.tauri-properties').click();
            const props = page.getByRole('region', { name: 'Properties', exact: true });
            await props.getByText(sample, { exact: true }).waitFor({ timeout: 5000 });
            await props.getByText('Write for current user', { exact: true }).waitFor({ timeout: 5000 });
            await expect(props.getByRole('button', { name: 'Edit permissions…' })).toBeEnabled();
            await page.getByRole('button', { name: 'Close Properties tab', exact: true }).click();
            const external = path.join(fixture, 'External update.txt');
            await fs.writeFile(external, 'refresh');
            const originalCard = page.getByRole('button', { name: 'External update.txt', exact: true });
            await originalCard.click({ modifiers: ['Control'], timeout: 5000 });
            assert.equal(await originalCard.getAttribute('aria-pressed'), 'true');
            await fs.rename(external, path.join(fixture, 'External rename.txt'));
            const renamedCard = page.getByRole('button', { name: 'External rename.txt', exact: true });
            await expect(renamedCard).toHaveAttribute('aria-pressed', 'true', { timeout: 5000 });
            if (openFile === '--open-file') await invoke('open_entry', { path: sample });

            await page.locator('.tauri-new-tab').click();
            await navigate(page, renamed.path);
            const templatesPath = path.join(fixture, 'Templates');
            await navigate(page, templatesPath);
            const closed = once(app, 'exit');
            await page.locator('.titlebar-close').click();
            assert.equal((await closed)[0], 0);
            await browser.close().catch(() => {});

            const restored = await launch('webview-restart');
            await restored.getByRole('tab', { name: templatesPath, exact: true, selected: true }).waitFor({ timeout: 10000 });
            await expect(restored.locator('.main')).toHaveAttribute('aria-busy', 'false');
            await restored.getByRole('tab', { name: fixture, exact: true }).waitFor({ timeout: 5000 });
            await restored.getByRole('button', { name: 'Back', exact: true }).click();
            await restored.getByRole('tab', { name: renamed.path, exact: true, selected: true }).waitFor({ timeout: 5000 });

            await restored.getByRole('tab', { name: fixture, exact: true }).click();
            const restoredHeaders = restored.locator('.tauri-list-header').first().locator('[data-column]');
            await expect.poll(() => restoredHeaders.evaluateAll(cells =>
                cells.map(cell => cell.dataset.column))).toEqual(order);
            const restoredCells = restored.getByRole('button', { name: 'Hello Windows.txt', exact: true }).locator('[data-column]');
            await expect.poll(() => restoredCells.evaluateAll(cells =>
                cells.map(cell => cell.dataset.column))).toEqual(order.slice(1));
            const nextWindow = restored.context().waitForEvent('page', { timeout: 10000 });
            await restored.getByRole('button', { name: 'Renamed folder', exact: true }).click({ button: 'right' });
            await restored.getByRole('menuitem', { name: 'Open in New Window', exact: true }).click();
            const secondary = await nextWindow;
            await secondary.getByRole('tab', { name: renamed.path, exact: true, selected: true }).waitFor({ timeout: 10000 });
            assert.equal(await secondary.getByRole('tab').count(), 1);
            await secondary.locator('.tauri-new-tab').click();
            await expect(secondary.getByRole('tab')).toHaveCount(2);
            await expect(secondary.locator('.main')).toHaveAttribute('aria-busy', 'false');
            await navigate(secondary, templatesPath);
            await secondary.reload();
            await secondary.getByRole('tab', { name: templatesPath, exact: true, selected: true }).waitFor();
            await expect(secondary.locator('.main')).toHaveAttribute('aria-busy', 'false');
            await expect(secondary.getByRole('tab')).toHaveCount(2);
            await secondary.getByRole('button', { name: 'Back', exact: true }).click();
            await secondary.getByRole('tab', { name: renamed.path, exact: true, selected: true }).waitFor();
            assert.equal(await restored.getByRole('tab', { selected: true }).getAttribute('aria-label'), fixture);

            const mainClosed = restored.waitForEvent('close', { timeout: 10000 });
            await restored.locator('.titlebar-close').click();
            await mainClosed;
            const watched = path.join(renamed.path, 'Secondary watch.txt');
            await fs.writeFile(watched, 'Secondary window still watches its own folder');
            await secondary.getByRole('button', { name: 'Secondary watch.txt', exact: true }).waitFor({ timeout: 5000 });
            const lastClosed = once(app, 'exit');
            await secondary.locator('.titlebar-close').click();
            assert.equal((await lastClosed)[0], 0);
        })()]);
        console.log('Windows WebView2 smoke passed');
    } finally {
        startup.abort();
        if (browser) await browser.close().catch(() => {});
        if (app?.pid && app.exitCode === null && app.signalCode === null) {
            const closed = once(app, 'exit');
            app.kill();
            await closed;
        }
        await fs.rm(fixture, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
        await Promise.all(shareFixtures.map(directory => fs.rm(directory, { recursive: true, force: true })));
    }
}

smoke().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
