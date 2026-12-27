const { test, expect } = require('@playwright/test');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const fs = require('node:fs');

test('renderer source has no executable HTML sinks or blob preview URLs', async () => {
    const renderer = path.resolve(__dirname, '../frontend/renderer');
    const files = [];
    const visit = directory => {
        for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
            const target = path.join(directory, entry.name);
            if (entry.isDirectory()) visit(target);
            else if (entry.name.endsWith('.js') || entry.name.endsWith('.html')) files.push(target);
        }
    };
    visit(renderer);

    const forbidden = [
        /\.innerHTML\b/,
        /\.outerHTML\b/,
        /\.insertAdjacentHTML\b/,
        /\bdocument\.write(?:ln)?\s*\(/,
        /\beval\s*\(/,
        /\bnew\s+Function\s*\(/,
        /blob:/,
    ];
    for (const file of files) {
        const source = fs.readFileSync(file, 'utf8');
        for (const pattern of forbidden) {
            expect(source, `${path.relative(process.cwd(), file)} matched ${pattern}`).not.toMatch(pattern);
        }
    }
});

async function chooseToolbarViewOption(page, name, value) {
    await page.getByRole('button', { name, exact: true }).click();
    await page.getByRole('menu', { name, exact: true }).locator(`[data-value="${value}"]`).click();
}

async function expectToolbarViewOption(page, name, value) {
    await page.getByRole('button', { name, exact: true }).click();
    await expect(page.getByRole('menu', { name, exact: true }).getByRole('menuitemradio', { checked: true }))
        .toHaveAttribute('data-value', value);
    await page.keyboard.press('Escape');
}

test.beforeEach(async ({ context }) => {
    await context.addInitScript(() => {
        Object.defineProperty(window, '__TAURI__', {
            configurable: true,
            set(value) {
                window.__TAURI_INTERNALS__ = {
                    ...value.core,
                    transformCallback: () => 1,
                    unregisterCallback: () => {}
                };
            },
            get() { return undefined; }
        });
    });
});

test('copy conflicts collect Keep and Overwrite choices without changing the clipboard', async ({ page }) => {
    await page.addInitScript(() => {
        Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' });
        window.copyCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'copy_supported') return true;
            if (command === 'delete_supported') return false;
            if (command === 'open_entry') throw new Error('<strong>Access denied</strong>');
            if (command === 'list_directory') return { entries: [
                { name: '<literal>', path: '/home/test/<literal>', size: 32, mtime: 1735408550 },
                { name: 'Beta', path: '/home/test/Beta', isDirectory: true }
            ], failures: [] };
            if (command === 'start_copy') {
                window.copyCalls.push({ sources: args.sources, overwrites: args.overwrites, destination: args.destination });
                args.progress.onmessage({ phase: 'finished', result: {
                    completed: args.overwrites.length ? ['/home/test/<literal>'] : [],
                    conflicts: args.overwrites.length ? [] : [
                        { source: '/source/<literal>', destination: '/home/test/<literal>', expected: 'version-one' },
                        { source: '/source/Beta', destination: '/home/test/Beta', expected: 'version-two' }
                    ], failures: [], cancelled: false, recovery: []
                } });
                return '12';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').first().click();
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    const dialog = page.getByRole('dialog', { name: 'Copy conflicts' });
    await expect(dialog).toBeVisible();
    await expect(dialog.locator('.tauri-conflict-row').first()).toContainText('/home/test/<literal>');
    await expect(dialog.locator('.tauri-conflict-row').first()).toContainText('Existing item');
    await expect(dialog.locator('.tauri-conflict-row').first()).toContainText('32 Bytes · Modified');
    await expect(dialog.locator('.tauri-conflict-row').first()).toContainText('Replace with');
    await expect(dialog.locator('literal')).toHaveCount(0);
    await dialog.locator('.tauri-conflict-row').first().getByRole('button', { name: 'Overwrite', exact: true }).click();
    expect(await page.evaluate(() => window.copyCalls.length)).toBe(1);
    const folderConflict = dialog.locator('.tauri-conflict-row').filter({ hasText: '/home/test/Beta' });
    await expect(folderConflict.locator('.bi-folder')).toHaveCount(1);
    await folderConflict.getByRole('button', { name: 'Keep', exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(page.locator('.footer .msg')).toHaveText('Copied “<literal>” to “Home”');
    const calls = await page.evaluate(() => window.copyCalls);
    expect(calls[1]).toEqual({
        sources: ['/source/<literal>'], destination: '/home/test',
        overwrites: [{ source: '/source/<literal>', destination: '/home/test/<literal>', expected: 'version-one' }]
    });
    await expect(page.getByRole('button', { name: 'Paste', exact: true })).toBeEnabled();
    const literal = page.getByRole('button', { name: '<literal>', exact: true });
    await literal.click();
    await page.locator('.tauri-properties').click();
    const properties = page.getByRole('region', { name: 'Properties', exact: true });
    await expect(properties.getByText('<literal>', { exact: true })).toBeVisible();
    await expect(properties.getByText('/home/test/<literal>', { exact: true })).toBeVisible();
    await expect(properties.locator('literal')).toHaveCount(0);
    await page.getByRole('button', { name: 'Close Properties tab', exact: true }).click();
    await literal.dblclick();
    const status = page.locator('.footer .msg');
    await expect(status).toHaveText('Could not open <literal>: <strong>Access denied</strong>');
    await expect(status.locator('literal, strong')).toHaveCount(0);
});

test('copy conflict Skip All, Cancel, and Escape preserve destinations without starting overwrite', async ({ page }) => {
    await page.addInitScript(() => {
        window.copyCount = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'copy_supported') return true;
            if (command === 'delete_supported') return false;
            if (command === 'list_directory') return { entries: [{ name: 'Alpha', path: '/home/test/Alpha' }], failures: [] };
            if (command === 'start_copy') {
                window.copyCount++;
                if (args.overwrites.length) throw new Error('Unexpected overwrite');
                args.progress.onmessage({ phase: 'finished', result: {
                    completed: [], conflicts: [
                        { source: '/source/Alpha', destination: '/home/test/Alpha', expected: 'v1' },
                        { source: '/source/Beta', destination: '/home/test/Beta', expected: 'v2' }
                    ], failures: [], cancelled: false
                } });
                return '9';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    const dialog = page.getByRole('dialog', { name: 'Copy conflicts' });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
    await dialog.getByRole('button', { name: 'Skip All' }).click();
    await expect(dialog).toBeHidden();
    await page.keyboard.press('Control+v');
    await expect(dialog).toBeVisible();
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toBeHidden();
    await expect(page.locator('.footer .msg')).not.toContainText('copy conflicts need a choice');
    await page.getByRole('button', { name: 'Paste', exact: true }).click();
    await expect(dialog).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await expect(page.locator('.footer .msg')).not.toContainText('copy conflicts need a choice');
    expect(await page.evaluate(() => window.copyCount)).toBe(3);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Alpha');
});

test('copy and paste retain sources and refresh the destination', async ({ page }) => {
    await page.clock.install();
    await page.addInitScript(() => {
        window.copyCalls = [];
        window.listCalls = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported') return true;
            if (command === 'copy_supported') return true;
            if (command === 'list_directory') {
                window.listCalls++;
                return { entries: [{ name: 'Alpha', path: '/home/test/Alpha', size: 5 }], failures: [] };
            }
            if (command === 'start_copy') {
                window.copyCalls.push({ sources: args.sources, destination: args.destination });
                window.updateCopy = bytes => args.progress.onmessage({
                    phase: 'copying', count: 1, bytes, totalBytes: 5, totalEntries: 1
                });
                window.finishMockCopy = () => {
                    args.progress.onmessage({ phase: 'finished', entries: [{
                        name: 'Alpha (Copy 1)', path: '/home/test/Alpha (Copy 1)', size: 5
                    }], result: {
                        completed: ['/home/test/Alpha (Copy 1)'], conflicts: [], failures: [], cancelled: false
                    } });
                };
                return '7';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const status = page.locator('.footer .msg');
    await expect(status).toHaveText('1 item');
    await page.clock.fastForward(3500);
    await expect(status).toBeEmpty();
    await page.locator('.tauri-entry').click();
    await expect(status).toContainText('“Alpha” selected');
    await page.evaluate(() => { window.originalCard = document.querySelector('.tauri-entry'); });
    await page.keyboard.press('Control+c');
    await expect(page.getByRole('button', { name: 'Paste' })).toBeEnabled();
    await page.keyboard.press('Control+v');
    const bar = page.getByRole('progressbar', { name: 'File operation progress' });
    await expect(bar).toHaveAttribute('value', '0');
    await page.evaluate(() => window.updateCopy(2));
    await expect(bar).toHaveAttribute('max', '5');
    await expect(bar).toHaveAttribute('value', '2');
    await expect(page.locator('#tauri-progress-status')).toHaveText('Copying: 2 Bytes of 5 Bytes');
    await page.clock.fastForward(3500);
    await expect(status).toBeEmpty();
    await expect(bar).toHaveAttribute('value', '2');
    await page.evaluate(() => window.updateCopy(5));
    await expect(page.locator('#tauri-progress-status')).toHaveText('Finishing: 5 Bytes of 5 Bytes');
    await page.evaluate(() => window.finishMockCopy());
    await expect(page.locator('.tauri-entry-name')).toHaveText(['Alpha', 'Alpha (Copy 1)']);
    await expect(status).toHaveText('Copied “Alpha” to “Home”');
    await expect(bar).toHaveCount(0);
    await page.clock.fastForward(3500);
    await expect(status).toHaveText('Copied “Alpha” to “Home”');
    expect(await page.evaluate(() => ({
        calls: window.listCalls,
        sameCard: window.originalCard === document.querySelector('.tauri-entry')
    }))).toEqual({ calls: 1, sameCard: true });
    expect(await page.evaluate(() => window.copyCalls)).toEqual([{
        sources: ['/home/test/Alpha'], destination: '/home/test'
    }]);
    await page.keyboard.press('Control+a');
    await expect(status).toContainText('2 items selected');
});

test('move updates both open folders without relisting either one', async ({ page }) => {
    await page.addInitScript(() => {
        window.listedFolders = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/destination/source';
            if (command === 'filesystem_root') return '/';
            if (command === 'copy_supported' || command === 'delete_supported') return true;
            if (command === 'list_directory') {
                window.listedFolders.push(args.path);
                return { entries: args.path === '/destination/source' ? [
                    { name: 'Alpha', path: '/destination/source/Alpha', size: 5 },
                    { name: 'Beta', path: '/destination/source/Beta', size: 6 }
                ] : [{ name: 'source', path: '/destination/source', isDirectory: true }], failures: [] };
            }
            if (command === 'folder_size') return window.moved ? 6 : 11;
            if (command === 'start_copy') {
                window.moved = true;
                args.progress.onmessage({ phase: 'finished', entries: [
                    { name: 'Alpha', path: '/destination/Alpha', size: 5 }
                ], result: {
                    completed: ['/destination/Alpha'], movedSources: args.sources,
                    conflicts: [], failures: [], cancelled: false
                } });
                return '9';
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.keyboard.press('Control+t');
    await page.keyboard.press('Control+l');
    await page.getByRole('combobox', { name: 'Location' }).fill('/destination');
    await page.getByRole('combobox', { name: 'Location' }).press('Enter');
    const size = page.locator('.tauri-entry[data-path="/destination/source"] [data-column="size"]');
    await expect(size).toHaveText('11 Bytes');
    await page.keyboard.press('Control+Shift+Tab');
    await page.locator('.tauri-entry[data-path="/destination/source/Alpha"]').click();
    await page.keyboard.press('Control+x');
    await expect(page.locator('.footer .msg')).toHaveText('Cut 1 item.');
    await page.keyboard.press('Control+Tab');
    await expect(page.getByRole('button', { name: 'Paste', exact: true })).toBeEnabled();
    const before = await page.evaluate(() => window.listedFolders.slice());
    await page.keyboard.press('Control+v');
    await expect(page.locator('.tauri-entry[data-path="/destination/Alpha"]')).toBeVisible();
    await expect(size).toHaveText('6 Bytes');
    await page.keyboard.press('Control+Shift+Tab');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Beta');
    expect(await page.evaluate(() => window.listedFolders)).toEqual(before);
});

test('Move to Trash and Undo restore the listing without permanent deletion', async ({ page }) => {
    await page.addInitScript(() => {
        Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' });
        const entry = { name: 'Alpha', path: '/home/test/Alpha', isDirectory: true };
        window.trashCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'delete_supported') return true;
            if (command === 'list_directory') return { entries: [entry], failures: [] };
            if (command === 'entry_properties') return entry;
            if (command === 'start_delete') window.trashCalls.push('permanent');
            if (command === 'trash_action') {
                window.trashCalls.push(args.paths);
                if (window.trashCalls.length === 1) throw new Error('Trash unavailable');
                return { completed: [entry.path], errors: [], canUndo: Boolean(args.paths.length) };
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const alpha = page.locator('.tauri-entry-name').filter({ hasText: 'Alpha' });
    await alpha.click({ button: 'right' });
    await page.keyboard.press('Escape');
    await page.keyboard.press('Delete');
    await expect(page.locator('.tauri-delete-dialog')).toBeHidden();
    await expect(page.locator('.footer .msg')).toContainText('Trash unavailable');
    await expect(alpha).toBeVisible();
    await alpha.click({ button: 'right' });
    const actions = page.getByRole('menuitem').filter({ hasText: /^(Move to Trash|Delete Permanently)$/ });
    await expect(actions).toHaveText(['Move to Trash', 'Delete Permanently']);
    await actions.last().click();
    await expect(page.getByRole('dialog')).toContainText('Permanently delete "Alpha"?');
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await alpha.click({ button: 'right' });
    await actions.first().click();
    await expect(alpha).toHaveCount(0);
    await page.keyboard.press('Control+z');
    await expect(alpha).toBeVisible();
    expect(await page.evaluate(() => window.trashCalls)).toEqual([['/home/test/Alpha'], ['/home/test/Alpha'], []]);
});

async function windowsPropertyFixture(page, isSymlink = false) {
    await page.addInitScript(isSymlink => {
        Object.defineProperty(navigator, 'platform', { value: 'Win32' });
        const entry = { name: 'Alpha', path: 'C:\\Alpha', size: 2, isSymlink };
        window.operations = [];
        window.__TAURI__ = { core: { invoke: async (command, args) => {
            if (command === 'home_directory' || command === 'filesystem_root') return 'C:\\';
            if (command === 'user_places') return [];
            if (command === 'delete_supported') return true;
            if (command === 'list_directory') return { entries: [entry], failures: [] };
            if (command === 'entry_properties') return {
                ...entry, windowsAccess: { read: true, write: Boolean(window.granted), delete: false }
            };
            if (command === 'edit_windows_permissions') {
                window.operations.push(args.path);
                if (window.operations.length === 1) throw new Error('Access denied');
                window.granted = true;
            }
            if (command === 'start_delete') window.operations.push('permanent');
            if (command === 'trash_action') {
                window.operations.push(args.paths);
                return { completed: [entry.path], errors: [], canUndo: !args.undo };
            }
            return null;
        } } };
    }, isSymlink);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
}

test('Delete never falls back to permanent deletion when Recycle Bin is unavailable', async ({ page }) => {
    await windowsPropertyFixture(page, true);
    await expect(page.locator('.tauri-trash')).toBeDisabled();
    await page.keyboard.press('Delete');
    await expect(page.locator('.tauri-delete-dialog')).toBeHidden();
    await page.locator('.tauri-entry').click({ button: 'right' });
    await expect(page.getByRole('menuitem', { name: 'Move to Recycle Bin' })).toHaveCount(0);
    await page.keyboard.press('Escape');
    await page.locator('.menu-item').filter({ hasText: /^Edit/ }).click();
    await expect(page.locator('[data-action="trash"]')).toBeHidden();
    await page.locator('[data-action="delete"]').press('Enter');
    await expect(page.getByRole('dialog', { name: 'Delete permanently?' })).toBeVisible();
    expect(await page.evaluate(() => window.operations)).toEqual([]);
});

test('Windows Recycle Bin and Undo restore a drive-root card without permanent deletion', async ({ page }) => {
    await windowsPropertyFixture(page);
    await page.getByRole('button', { name: 'Move to Recycle Bin', exact: true }).click();
    await expect(page.locator('.tauri-entry')).toHaveCount(0);
    await page.keyboard.press('Control+z');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Alpha');
    expect(await page.evaluate(() => window.operations)).toEqual([['C:\\Alpha'], []]);
});

test('Windows permission editor retains denied access and refreshes after a successful edit', async ({ page }) => {
    await windowsPropertyFixture(page);
    await page.locator('.tauri-properties').click();
    const edit = page.getByRole('button', { name: 'Edit permissions…' });
    const write = page.getByText('Write for current user', { exact: true }).locator('+ dd');
    await expect(write).toHaveText('No');
    await edit.click();
    await expect(page.getByText('Access denied', { exact: true })).toBeVisible();
    await expect(write).toHaveText('No');
    await edit.click();
    await expect(write).toHaveText('Yes');
    await expect(edit).toBeEnabled();
    expect(await page.evaluate(() => window.operations)).toEqual(['C:\\Alpha', 'C:\\Alpha']);
});

test('delete requires confirmation and removes completed cards in place', async ({ page }) => {
    await page.addInitScript(() => {
        window.deleteCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported') return true;
            if (command === 'list_directory') return { entries: [
                { name: 'Alpha', path: '/home/test/Alpha', contentType: 'text/plain', mtime: 10 },
                { name: 'Beta', path: '/home/test/Beta', contentType: 'text/plain', mtime: 20 }
            ], failures: [] };
            if (command === 'start_delete') {
                window.deleteCalls.push({ parent: args.parent, names: args.names });
                args.progress.onmessage({ phase: 'scanning', count: 2 });
                args.progress.onmessage({ phase: 'deleting', removed: 1, total: 1 });
                args.progress.onmessage({ phase: 'finished', result: { completed: ['Alpha'], failures: [], cancelled: false, removed: 1, total: 1 } });
                return '1';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(2);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('a');
    await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
    await expect(page.locator('.tauri-trash')).toBeEnabled();
    await page.keyboard.press('Shift+Delete');
    const dialog = page.getByRole('dialog', { name: 'Delete permanently?' });
    await expect(dialog).toContainText('"Alpha"');
    await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
    await expect(dialog.getByRole('button')).toHaveCount(2);
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    expect(await page.evaluate(() => window.deleteCalls)).toEqual([]);
    await page.evaluate(() => { window.retainedCard = document.querySelector('.tauri-entry[data-path="/home/test/Beta"]'); });
    await page.keyboard.press('Shift+Delete');
    await dialog.getByRole('button', { name: 'Delete Permanently', exact: true }).click();
    await expect(page.locator('.tauri-entry-name')).toHaveText('Beta');
    expect(await page.evaluate(() => window.retainedCard === document.querySelector('.tauri-entry[data-path="/home/test/Beta"]'))).toBe(true);
    await expect(filter).toHaveText('a');
    await expect(page.locator('.tauri-group-heading')).toHaveText('Documents');
    expect(await page.evaluate(() => window.deleteCalls)).toEqual([{ parent: '/home/test', names: ['Alpha'] }]);
});

for (const outcome of ['cancellation', 'partial failure', 'partial failure with filter focused']) {
    test(`delete retains selection and focus after ${outcome}`, async ({ page }) => {
        await page.clock.install();
        await page.addInitScript(() => {
            window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
                if (command === 'home_directory') return '/home/test';
                if (command === 'filesystem_root') return '/';
                if (command === 'user_places') return [];
                if (command === 'delete_supported') return true;
                if (command === 'list_directory') return { entries: [
                    { name: 'Alpha', path: '/home/test/Alpha', mtime: 10 },
                    { name: 'Beta', path: '/home/test/Beta', mtime: 20 }
                ], failures: [] };
                if (command === 'start_delete') {
                    window.deleteProgress = args.progress;
                    args.progress.onmessage({ phase: 'deleting', removed: 1, total: 2 });
                    return '42';
                }
                if (command === 'cancel_delete') {
                    if (args.id !== '42') throw new Error('Wrong operation');
                    window.deleteProgress.onmessage({ phase: 'finished', result: { completed: ['Alpha'], failures: [], cancelled: true, removed: 1, total: 2 } });
                    return;
                }
                throw new Error(`Unexpected command: ${command}`);
            } } };
        });
        await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
        await expect(page.locator('.tauri-entry')).toHaveCount(2);
        await page.keyboard.press('Control+a');
        await expect(page.locator('.tauri-trash')).toBeEnabled();
        await page.keyboard.press('Shift+Delete');
        await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
        await expect(page.locator('.progress_status')).toHaveText('Deleting: 1 of 2');
        const filter = page.getByRole('textbox', { name: 'Filter files' });
        const changedFocus = outcome.endsWith('filter focused');
        if (changedFocus) await filter.focus();
        if (outcome === 'cancellation') {
            await page.clock.fastForward(20001);
            await expect(page.locator('.footer .msg')).toHaveAttribute('data-state', 'error');
            await expect(page.locator('.footer .msg')).toContainText('The filesystem is taking too long to respond.');
            await expect(page.locator('.progress_cancel')).toBeEnabled();
            await page.locator('.progress_cancel').click();
        } else {
            await page.evaluate(() => window.deleteProgress.onmessage({ phase: 'finished', result: {
                completed: ['Alpha'], failures: [{ name: 'Beta', message: 'Access denied' }],
                cancelled: false, removed: 1, total: 2
            } }));
        }
        await expect(page.locator('.tauri-entry-name')).toHaveText('Beta');
        await expect(page.locator('.tauri-entry')).toHaveAttribute('aria-pressed', 'true');
        await expect(changedFocus ? filter : page.locator('.tauri-entry')).toBeFocused();
        await expect(page.locator('.footer .msg')).toHaveText(outcome === 'cancellation'
            ? 'Delete cancelled after removing 1 item.'
            : 'Delete incomplete after removing 1 item. Beta: Access denied');
        await expect(page.locator('.progress')).toBeHidden();
    });
}

test('early cancellation failure keeps delete active and allows retry', async ({ page }) => {
    await page.addInitScript(() => {
        window.cancelAttempts = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported') return true;
            if (command === 'list_directory') return { entries: [
                { name: 'Keep', path: '/home/test/Keep' }
            ], failures: [] };
            if (command === 'start_delete') {
                window.deleteProgress = args.progress;
                return new Promise(resolve => { window.resolveDelete = () => resolve('42'); });
            }
            if (command === 'cancel_delete') {
                window.cancelAttempts++;
                if (window.cancelAttempts === 1) throw new Error('Temporary IPC failure');
                window.deleteProgress.onmessage({ phase: 'finished', result: {
                    completed: [], failures: [], cancelled: true, removed: 0, total: 1
                } });
                return;
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await expect(page.locator('.tauri-trash')).toBeEnabled();
    await page.keyboard.press('Shift+Delete');
    await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
    await page.locator('.progress_cancel').click();
    await page.evaluate(() => window.resolveDelete());
    await expect(page.locator('.progress_status')).toHaveText('Could not cancel: Temporary IPC failure');
    await expect(page.locator('.tauri-trash')).toBeDisabled();
    await expect(page.locator('.progress_cancel')).toBeEnabled();
    await page.locator('.progress_cancel').click();
    await expect(page.locator('.progress')).toBeHidden();
    await expect(page.locator('.tauri-entry-name')).toHaveText('Keep');
    expect(await page.evaluate(() => window.cancelAttempts)).toBe(2);
});

test('delete completion does not change a newer navigation', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported') return true;
            if (command === 'list_directory') return { entries: [
                { name: args.path === '/new' ? 'Current' : 'Original', path: `${args.path}/item` }
            ], failures: [] };
            if (command === 'start_delete') {
                window.deleteProgress = args.progress;
                return '1';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await expect(page.locator('.tauri-trash')).toBeEnabled();
    await page.keyboard.press('Shift+Delete');
    await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/new');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await page.evaluate(() => window.deleteProgress.onmessage({ phase: 'finished', result: { completed: ['Original'], failures: [], cancelled: false, removed: 1, total: 1 } }));
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await expect(page.locator('.location')).toHaveValue('/new');
});

test('bridge rejects unsupported commands and CSP blocks inline scripts and blob images', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: [], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByText('This folder is empty')).toBeVisible();
    const bridge = await page.evaluate(async () => {
        let rejected = false;
        try { await window.sfmBridge.invoke('unlisted_command'); } catch { rejected = true; }
        return { rejected, globalExposed: typeof window.__TAURI__ !== 'undefined' };
    });
    expect(bridge).toEqual({ rejected: true, globalExposed: false });
    await page.evaluate(() => {
        window.policyViolations = [];
        document.addEventListener('securitypolicyviolation', event => window.policyViolations.push(event.effectiveDirective));
        const script = document.createElement('script');
        script.textContent = 'window.inlineScriptRan = true';
        document.body.append(script);
        const image = new Image();
        const url = URL.createObjectURL(new Blob(['image'], { type: 'image/png' }));
        image.addEventListener('error', () => URL.revokeObjectURL(url), { once: true });
        image.src = url;
        document.body.append(image);
    });
    await expect.poll(() => page.evaluate(() => window.policyViolations)).toContain('script-src-elem');
    await expect.poll(() => page.evaluate(() => window.policyViolations)).toContain('img-src');
    expect(await page.evaluate(() => window.inlineScriptRan)).toBeUndefined();
});

test('new folder and rename preserve entries on collision and cancellation', async ({ page }) => {
    await page.addInitScript(() => {
        const entries = [{ name: 'Taken', path: '/home/test/Taken', isDirectory: true, contentType: 'inode/directory', mtime: 1 }];
        window.operationCalls = [];
        window.listCalls = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') {
                window.listCalls++;
                return { entries: structuredClone(entries), failures: [] };
            }
            if (command === 'create_folder') {
                window.operationCalls.push({ command, args });
                const entry = { name: 'New Folder', path: '/home/test/New Folder', isDirectory: true, contentType: 'inode/directory', mtime: 2 };
                entries.push(entry);
                return { path: entry.path, entry };
            }
            if (command === 'rename_entry') {
                window.operationCalls.push({ command, args });
                if (entries.some(entry => entry.name === args.newName)) throw new Error('Already exists');
                const entry = entries.find(item => item.name === args.sourceName);
                entry.name = args.newName;
                entry.path = `${args.parent}/${args.newName}`;
                return entry.path;
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Taken');
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await page.getByRole('button', { name: 'List View' }).click();
    const retained = await page.getByRole('button', { name: 'Taken', exact: true }).elementHandle();
    await page.getByRole('button', { name: 'New Folder' }).click();
    const editor = page.locator('.tauri-inline-rename');
    const name = page.getByRole('textbox', { name: 'Name', exact: true });
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(name).toHaveValue('New Folder');
    await page.emulateMedia({ colorScheme: 'light' });
    await expect(name).toHaveCSS('background-color', 'rgb(244, 244, 244)');
    await page.emulateMedia({ colorScheme: 'dark' });
    await expect(name).toHaveCSS('background-color', 'rgb(52, 52, 52)');
    expect(await page.getByRole('button', { name: 'Taken', exact: true })
        .evaluate((card, original) => card === original, retained)).toBe(true);
    expect(await page.evaluate(() => window.listCalls)).toBe(1);
    await name.fill('../Outside');
    await name.press('Enter');
    await expect(editor.getByRole('alert')).toHaveText('Enter a single file or folder name.');
    expect(await page.evaluate(() => window.operationCalls.map(call => call.command))).toEqual(['create_folder']);
    await name.fill('Taken');
    await name.press('Enter');
    await expect(editor.getByRole('alert')).toHaveText('Already exists');
    await expect(name).toHaveAttribute('aria-invalid', 'true');
    await expect(name).toBeFocused();
    await expect(page.locator('.tauri-entry-name')).toHaveText(['New Folder', 'Taken']);
    await name.fill('Project');
    await name.press('Enter');
    await expect(editor).toBeHidden();
    await expect(page.locator('.tauri-entry-name')).toHaveText(['Project', 'Taken']);
    await expect(page.locator('.tauri-entry[aria-pressed="true"] .tauri-entry-name')).toHaveText('Project');
    await page.locator('.tauri-entry').filter({ hasText: 'Project' }).focus();
    await page.keyboard.press('F2');
    await expect(name).toHaveValue('Project');
    await name.fill('Cancelled');
    await name.press('Escape');
    await expect(editor).toBeHidden();
    await expect(page.getByRole('button', { name: 'Project', exact: true })).toBeFocused();
    await expect(page.locator('.tauri-entry-name')).toHaveText(['Project', 'Taken']);
    const calls = await page.evaluate(() => window.operationCalls);
    expect(calls).toEqual([
        { command: 'create_folder', args: { parent: '/home/test' } },
        { command: 'rename_entry', args: { parent: '/home/test', sourceName: 'New Folder', newName: 'Taken' } },
        { command: 'rename_entry', args: { parent: '/home/test', sourceName: 'New Folder', newName: 'Project' } }
    ]);
});

test('pending folder creation cannot replace a newer navigation', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return {
                entries: [{ name: args.path === '/new' ? 'Current' : 'Original', path: `${args.path}/item`, isDirectory: false }], failures: []
            };
            if (command === 'create_folder') return new Promise(resolve => { window.finishCreation = resolve; });
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Original');
    await page.getByRole('button', { name: 'New Folder' }).click();
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/new');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await page.evaluate(async () => {
        window.finishCreation({
            path: '/home/test/New Folder',
            entry: { name: 'New Folder', path: '/home/test/New Folder', isDirectory: true }
        });
        await Promise.resolve();
        await Promise.resolve();
    });
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await expect(page.locator('.tauri-inline-rename')).toBeHidden();
    await expect(page.locator('.location')).toHaveValue('/new');
});

test('a pending rename does not affect a newer navigation after cancel', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return {
                entries: [{ name: args.path === '/new' ? 'Current' : 'Original', path: `${args.path}/item`, isDirectory: false }], failures: []
            };
            if (command === 'rename_entry') return new Promise(resolve => { window.finishRename = resolve; });
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await page.getByRole('button', { name: 'Rename', exact: true }).click();
    const name = page.getByRole('textbox', { name: 'Name', exact: true });
    await name.fill('Renamed');
    await name.press('Enter');
    await expect(name).toHaveJSProperty('readOnly', true);
    await name.press('Escape');
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/new');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await page.evaluate(async () => {
        window.finishRename('/home/test/Renamed');
        await Promise.resolve();
        await Promise.resolve();
    });
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await expect(page.locator('.tauri-inline-rename')).toBeHidden();
    await expect(page.locator('.location')).toHaveValue('/new');
});

test('new folder retains an active filter when the created entry is hidden by it', async ({ page }) => {
    await page.addInitScript(() => {
        const entries = [];
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: structuredClone(entries), failures: [] };
            if (command === 'create_folder') {
                const entry = { name: 'New Folder', path: '/home/test/New Folder', isDirectory: true };
                entries.push(entry);
                return { path: entry.path, entry };
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByText('This folder is empty')).toBeVisible();
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('unrelated');
    await page.getByRole('button', { name: 'New Folder' }).click();
    await expect(page.locator('.footer .msg')).toHaveText('Folder created. Clear the filter to see it.');
    await expect(filter).toHaveText('unrelated');
    await expect(page.locator('.tauri-inline-rename')).toBeHidden();
    await filter.press('Escape');
    await expect(page.locator('.tauri-entry-name')).toHaveText('New Folder');
});

test('lossy and ambiguous entries cannot be renamed or opened', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: [
                { name: 'bad-\ufffd', path: '/home/test/bad-\ufffd', isDirectory: true, isLossy: true },
                { name: 'bad-\ufffd', path: '/home/test/bad-\ufffd', isDirectory: true, isLossy: false }
            ], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const entries = page.locator('.tauri-entry');
    await expect(entries).toHaveCount(2);
    await entries.first().click();
    await expect(page.getByRole('button', { name: 'Rename', exact: true })).toBeDisabled();
    await page.keyboard.press('F2');
    await expect(page.locator('.tauri-inline-rename')).toBeHidden();
    await entries.first().dblclick();
    await expect(page.locator('.footer .msg')).toHaveText('Cannot open a folder with an unsupported path encoding.');
    await expect(page.locator('.location')).toHaveValue('/home/test');
    await entries.last().click();
    await expect(page.getByRole('button', { name: 'Rename', exact: true })).toBeDisabled();
});

test('bundled icon font renders navigation and file icons', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return {
                entries: [
                    { name: 'Folder', path: '/home/test/Folder', isDirectory: true },
                    { name: 'File.txt', path: '/home/test/File.txt', isDirectory: false }
                ], failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(2);
    const icons = await page.evaluate(async () => {
        const fonts = await document.fonts.load('16px bootstrap-icons');
        return {
            loaded: fonts.length > 0 && fonts.every(font => font.status === 'loaded'),
            styles: ['#btn_back .bi', '.tauri-place .bi', '.tauri-new-tab .bi'].map(selector => {
                const element = document.querySelector(selector);
                const style = getComputedStyle(element, '::before');
                return { content: style.content, family: style.fontFamily };
            })
        };
    });
    expect(icons.loaded).toBe(true);
    for (const style of icons.styles) {
        expect(style.content).not.toBe('none');
        expect(style.content).not.toBe('normal');
        expect(style.family).toContain('bootstrap-icons');
    }
    await expect(page.locator('.tauri-entry-icon')).toHaveCount(2);
    for (const image of await page.locator('.tauri-entry-icon').all()) {
        await expect.poll(() => image.evaluate(element => element.complete && element.naturalWidth > 0)).toBe(true);
    }
});

test('file types and emblems render in grid, grouped and list views', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return false;
            if (command === 'list_directory') return { entries: [
                { name: 'Folder', path: '/home/test/Folder', isDirectory: true, isWritable: true },
                { name: 'Image', path: '/home/test/Image', contentType: 'image/png', isWritable: true },
                { name: 'Music', path: '/home/test/Music', contentType: 'audio/mpeg', isWritable: true },
                { name: 'Report', path: '/home/test/Report', contentType: 'application/pdf', isSymlink: true, isWritable: false },
                { name: 'Unknown', path: '/home/test/Unknown', contentType: 'application/octet-stream', isWritable: true }
            ], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const card = name => page.locator('.tauri-entry').filter({ has: page.locator('.tauri-entry-name', { hasText: name }) });
    await expect(page.locator('.tauri-entry')).toHaveCount(5);
    await expect(card('Folder').locator('.tauri-entry-icon')).toHaveAttribute('src', 'icons/folder.svg');
    await expect(card('Image').locator('.tauri-entry-icon')).toHaveAttribute('src', 'icons/image-generic.svg');
    await expect(card('Music').locator('.tauri-entry-icon')).toHaveClass(/bi-file-earmark-music/);
    await expect(card('Report').locator('.tauri-entry-icon')).toHaveClass(/bi-file-earmark-pdf/);
    await expect(card('Report')).toHaveAttribute('aria-label', 'Report, symbolic link, read only');
    await expect(card('Report').locator('.tauri-icon-symlink')).toBeVisible();
    await expect(card('Report').locator('.tauri-icon-readonly')).toBeVisible();
    await expect(card('Unknown').locator('.tauri-entry-icon')).toHaveAttribute('src', 'icons/file.png');
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(card('Report').locator('.tauri-icon-readonly')).toBeVisible();
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(card('Report').locator('.tauri-entry-icon')).toHaveClass(/bi-file-earmark-pdf/);
    await expect(card('Report').locator('.tauri-icon-symlink')).toBeVisible();
});

test('special folder entries request distinct theme icons in grid and list view', async ({ page }) => {
    const icon = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/lO8AAAAASUVORK5CYII=';
    await page.addInitScript(icon => {
        window.folderIconCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return {
                entries: [
                    { name: 'Documents', path: '/home/test/Documents', folderIcon: 'folder-documents' },
                    { name: 'Music', path: '/home/test/Music', folderIcon: 'folder-music' },
                    { name: 'Ordinary folder', path: '/home/test/ordinary' }
                ].map(entry => ({ ...entry, isDirectory: true })),
                failures: []
            };
            if (command === 'system_file_icon') {
                window.folderIconCalls.push(args.folderIcon || 'folder');
                return icon;
            }
            return null;
        } } };
    }, icon);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const musicIcon = page.getByRole('button', { name: 'Music', exact: true }).locator('.tauri-entry-icon');
    await expect(musicIcon).toHaveAttribute('src', icon);
    await expect.poll(() => page.evaluate(() => window.folderIconCalls.slice().sort()))
        .toEqual(['folder', 'folder-documents', 'folder-music']);
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await expect(page.locator('.list_view').getByRole('button', { name: 'Music', exact: true }).locator('.tauri-entry-icon'))
        .toHaveAttribute('src', icon);
    expect(await page.evaluate(() => window.folderIconCalls.length)).toBe(3);
});

test('native icons are deduplicated and detached cards ignore late replies', async ({ page }) => {
    await page.addInitScript(() => {
        window.iconCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return false;
            if (command === 'list_directory') return {
                entries: args.path === '/home/test'
                    ? Array.from({ length: 8 }, (_, index) => ({ name: `Song ${index}`, path: `/home/test/song-${index}`, contentType: 'audio/mpeg' }))
                    : [{ name: 'Current', path: '/new/current' }], failures: []
            };
            if (command === 'system_file_icon') {
                window.iconCalls.push(args);
                return new Promise(resolve => { window.finishIcon = resolve; });
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(8);
    await expect.poll(() => page.evaluate(() => window.iconCalls.length)).toBe(1);
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/new');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await page.evaluate(() => window.finishIcon('data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/lO8AAAAASUVORK5CYII='));
    await expect(page.locator('.tauri-entry-name')).toHaveText('Current');
    await expect(page.locator('.tauri-entry-icon')).toHaveAttribute('src', 'icons/file.png');
    expect(await page.evaluate(() => window.iconCalls.length)).toBe(1);
});

test('icon theme changes refresh visible icons and ignore previous theme replies', async ({ page }) => {
    const origin = 'http://127.0.0.1:4173';
    const oldIcon = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/lO8AAAAASUVORK5CYII=';
    await page.route(`${origin}/**`, route => route.fulfill({
        path: path.join(__dirname, '../frontend', new URL(route.request().url()).pathname)
    }));
    await page.addInitScript(() => {
        const callbacks = new Map();
        window.iconRequests = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'load_config') return {
                'sfm.workspace.v1': JSON.stringify([
                    { name: 'Pinned folder', path: '/home/test/folder', isDirectory: true },
                    { name: 'Pinned song', path: '/home/test/song', isDirectory: false, contentType: 'audio/mpeg' },
                    { name: 'Quarterly report', path: '/home/test/report.pdf', isDirectory: false }
                ])
            };
            if (command === 'list_directory') return { entries: [
                { name: 'Folder', path: '/home/test/folder', isDirectory: true },
                { name: 'Song', path: '/home/test/song', contentType: 'audio/mpeg' }
            ], failures: [] };
            if (command === 'system_file_icon' && args.extension === 'pdf') {
                return window.legacyPdfIcon;
            }
            if (command === 'system_file_icon') return new Promise(resolve => {
                window.iconRequests.push({ type: args.contentType, resolve });
            });
            if (command === 'plugin:event|listen' && args.event === 'icon-theme-changed') {
                window.changeIconTheme = () => callbacks.get(args.handler)({ payload: null });
            }
            return [];
        } } };
        window.__TAURI_INTERNALS__.transformCallback = callback => {
            const id = callbacks.size + 1;
            callbacks.set(id, callback);
            return id;
        };
    });
    await page.addInitScript(icon => { window.legacyPdfIcon = icon; }, previewPng);
    await page.goto(`${origin}/renderer/index.html`);
    const folder = page.getByRole('button', { name: 'Folder', exact: true });
    const song = page.getByRole('button', { name: 'Song', exact: true });
    if (process.platform === 'linux') {
        await expect(folder.locator('.tauri-entry-icon.bi-folder-fill')).toBeVisible();
    }
    await folder.click();
    await expect.poll(() => page.evaluate(() => window.iconRequests.length)).toBe(2);
    await page.evaluate(icon => window.iconRequests.find(request => request.type === 'audio/mpeg').resolve(icon), oldIcon);
    await expect(song.locator('.tauri-entry-icon')).toHaveAttribute('src', oldIcon);
    await page.evaluate(() => window.changeIconTheme());
    await expect.poll(() => page.evaluate(() => window.iconRequests.length)).toBe(4);
    await page.evaluate(icon => window.iconRequests.slice(2).forEach(request => request.resolve(icon)), previewPng);
    await page.evaluate(icon => window.iconRequests.find(request => request.type === 'inode/directory').resolve(icon), oldIcon);
    await expect(folder.locator('.tauri-entry-icon')).toHaveAttribute('src', previewPng);
    await expect(song.locator('.tauri-entry-icon')).toHaveAttribute('src', previewPng);
    await expect(page.getByRole('button', { name: 'Pinned folder' }).locator('.tauri-entry-icon'))
        .toHaveAttribute('src', previewPng);
    await expect(page.getByRole('button', { name: 'Pinned song' }).locator('.tauri-entry-icon'))
        .toHaveAttribute('src', previewPng);
    await expect(page.getByRole('button', { name: 'Quarterly report' }).locator('.tauri-entry-icon'))
        .toHaveAttribute('src', previewPng);
    await expect(folder).toHaveAttribute('aria-pressed', 'true');
});

test('sidebar uses platform folder paths and marks unported views unavailable', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [{ name: 'Documents', path: '/custom/documents' }];
            if (command === 'list_directory') return {
                entries: [{ name: args.path === '/custom/documents' ? 'Document.txt' : 'Home.txt', path: `${args.path}/file`, isDirectory: false }],
                failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByRole('button', { name: 'Dashboard', exact: true })).toBeEnabled();
    await expect(page.getByRole('button', { name: 'Recent', exact: true })).toBeDisabled();
    const documents = page.getByRole('button', { name: 'Documents', exact: true });
    await documents.click({ modifiers: ['Control'] });
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/custom/documents');
    await page.getByRole('tab', { name: '/home/test', exact: true }).click();
    await documents.click();
    await expect(page.getByRole('tab')).toHaveCount(2);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Document.txt');
    await expect(page.locator('.location')).toHaveValue('/custom/documents');
    const sidebar = page.locator('#tauri-sidebar');
    for (const name of ['Workspace', 'Remote', 'Devices']) {
        const toggle = sidebar.getByRole('button', { name, exact: true });
        await expect(toggle).toHaveAttribute('aria-expanded', 'true');
        await toggle.press('Space');
        await expect(toggle).toHaveAttribute('aria-expanded', 'false');
        await expect(sidebar.getByRole('group', { name, exact: true })).toHaveCount(0);
    }
    await page.reload();
    for (const name of ['Workspace', 'Remote', 'Devices']) {
        const toggle = sidebar.getByRole('button', { name, exact: true });
        await expect(toggle).toHaveAttribute('aria-expanded', 'false');
        await toggle.click();
        await expect(sidebar.getByRole('group', { name, exact: true })).toBeVisible();
    }
});

test('Dashboard combines files and folders in the standard listing', async ({ page }) => {
    await page.addInitScript(() => {
        localStorage.setItem('sfm.workspace.v1', JSON.stringify([
            { name: 'Projects', path: '/home/test/Projects', isDirectory: true }
        ]));
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'parent_directory') return '/home/test';
            if (command === 'user_places') return [];
            if (command === 'list_devices') return [{ name: 'USB', path: '/media/usb', mounted: true }];
            if (command === 'device_disk_space') return { total: 4096, available: args.path === '/media/usb' ? 512 : 2048 };
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_dashboard') {
                window.dashboardPaths = args.workspacePaths;
                return { entries: [
                    { name: 'Report.txt', path: '/other/Report.txt', contentType: 'text/plain' },
                    ...args.workspacePaths.map(path => ({
                        name: 'Projects', path, isDirectory: true, contentType: 'inode/directory'
                    }))
                ], failures: [] };
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.getByRole('button', { name: 'Dashboard', exact: true }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('Dashboard');
    const stats = page.getByRole('region', { name: 'Disk Stats' });
    const workspace = page.getByRole('region', { name: 'Workspace' });
    const shortcut = workspace.getByRole('button', { name: 'Projects' });
    await expect(shortcut).toHaveClass(/card tauri-workspace-card/);
    await expect(shortcut.locator('.tauri-entry-icon')).toBeVisible();
    await expect(shortcut.locator('.tauri-entry-content')).toBeVisible();
    await expect(workspace.locator('.grid_view.grid3')).toBeVisible();
    await expect(stats.getByRole('button')).toHaveText(['Home', 'File System', 'USB']);
    await expect(stats.locator('.tauri-dashboard-ring[data-level="normal"]')).toHaveCount(2);
    await expect(stats.locator('.tauri-dashboard-ring[data-level="critical"]')).toHaveCount(1);
    await expect(stats.getByText('3.5 kB Used · 512 Bytes Free')).toBeVisible();
    const listing = page.locator('.tauri-directory');
    await expect(listing.locator('.tauri-entry-name')).toHaveText(['Projects', 'Report.txt']);
    expect(await page.evaluate(() => window.dashboardPaths)).toEqual(['/home/test/Projects']);
    await expect(listing.locator('.tauri-group-heading')).toHaveCount(0);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(listing.locator('.tauri-group-heading')).toHaveCount(2);
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(listing).toHaveAttribute('data-view', 'list');
    await expect(workspace.locator('.list_view')).toBeVisible();
    await expect(shortcut.locator('.tauri-entry-content')).toHaveCount(0);
    await expect(shortcut).toHaveCSS('grid-template-columns',
        await listing.getByRole('button', { name: 'Projects' }).evaluate(row => getComputedStyle(row).gridTemplateColumns));
    await shortcut.focus();
    await shortcut.press('Enter');
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test/Projects');
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await expect(shortcut).toBeVisible();
    await shortcut.click({ button: 'right' });
    const workspaceMenu = page.getByRole('menu', { name: 'Workspace actions' });
    await workspaceMenu.getByRole('menuitem', { name: 'Rename' }).click();
    const rename = workspace.getByRole('textbox', { name: 'Workspace name' });
    await expect(rename).toBeFocused();
    await rename.fill('Pinned Projects');
    await rename.press('Enter');
    const renamed = workspace.getByRole('button', { name: 'Pinned Projects' });
    await expect(renamed).toBeFocused();
    await expect(listing.getByRole('button', { name: 'Projects' })).toBeVisible();
    await renamed.press('Shift+F10');
    await workspaceMenu.getByRole('menuitem', { name: 'Open Location' }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await renamed.click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Remove From Workspace' }).click();
    await expect(listing.locator('.tauri-entry-name')).toHaveText(['Report.txt']);
    await expect(workspace.getByText('No workspace items')).toBeVisible();
    await expect(stats.getByRole('button', { name: 'USB' })).toBeVisible();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('Dashboard');
    await stats.getByRole('button', { name: 'USB' }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/media/usb');
    await expect(stats).toHaveCount(0);
});

test('Windows Recent and Dashboard show local files first and ignore stale remote replies', async ({ page }) => {
    await page.addInitScript(() => {
        const home = 'C:\\Users\\Test';
        window.pendingRecent = [];
        window.__TAURI__ = { core: { invoke: async (command, args) => {
            if (command === 'home_directory') return home;
            if (command === 'filesystem_root') return 'C:\\';
            if (command === 'user_places' || command === 'list_devices') return [];
            if (command === 'recent_supported') return true;
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_recent' || command === 'list_dashboard') {
                const paths = ['\\\\server\\share\\Remote.txt', 'Z:\\Late.txt', 'Z:\\Missing.txt'];
                return {
                    entries: [{ name: 'Local.txt', path: home + '\\Local.txt' }], failures: [],
                    deferred: paths.map(path => ({ path, uri: path }))
                };
            }
            if (command === 'load_recent_entry') {
                if (args.uri.endsWith('Missing.txt')) return null;
                return new Promise(resolve => window.pendingRecent.push(() => resolve({
                    name: args.uri.split('\\').pop(), path: args.uri
                })));
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const files = page.locator('.tauri-directory .tauri-entry-name');
    for (const view of ['Recent', 'Dashboard']) {
        await page.getByRole('button', { name: view, exact: true }).click();
        await expect.poll(() => page.evaluate(() => window.pendingRecent.length)).toBe(2);
        await expect(files).toHaveText(['Local.txt']);
        await files.first().click();
        await page.evaluate(() => window.pendingRecent.shift()());
        await expect(files).toHaveText(['Local.txt', 'Remote.txt']);
        await expect(page.locator('.tauri-directory .highlight_select')).toHaveCount(1);
        await page.getByRole('button', { name: 'Back', exact: true }).click();
        await expect(files).toHaveCount(0);
        await page.evaluate(() => window.pendingRecent.shift()());
        await expect(files).toHaveCount(0);
    }
});

test('Recent uses the shared view, grouping, and filter controls', async ({ page }) => {
    await page.addInitScript(() => {
        window.recentOpened = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'recent_supported') return true;
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_recent') return { entries: [
                { name: 'Report.txt', path: '/other/Report.txt', contentType: 'text/plain', size: 10 },
                { name: 'Photo.png', path: '/images/Photo.png', contentType: 'image/png', size: 490 }
            ], failures: [], deferred: [
                { uri: 'file:///mnt/share/Network.pdf', path: '/mnt/share/Network.pdf' },
                { uri: 'file:///mnt/share/Missing.txt', path: '/mnt/share/Missing.txt' }
            ] };
            if (command === 'load_recent_entry') {
                if (args.uri.endsWith('Missing.txt')) return null;
                return new Promise(resolve => { window.resolveRecentEntry = resolve; });
            }
            if (command === 'open_entry') { window.recentOpened.push(args.path); return null; }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.getByRole('button', { name: 'Recent', exact: true }).click({ modifiers: ['Control'] });
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('Recent');
    await expect(page.getByRole('tab')).toHaveCount(2);
    const listing = page.locator('.tauri-directory');
    await expect(listing.locator('.tauri-group-heading')).toHaveCount(0);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(listing.locator('.tauri-group-heading')).toHaveCount(2);
    await expect(listing.getByRole('button', { name: 'Network.pdf' })).toHaveCount(0);
    await listing.getByRole('button', { name: 'Report.txt' }).evaluate(card => { window.recentCard = card; });
    await page.evaluate(() => window.resolveRecentEntry({
        name: 'Network.pdf', path: '/mnt/share/Network.pdf', contentType: 'application/pdf', size: 120
    }));
    const documents = listing.locator('.tauri-group').filter({ has: page.getByRole('heading', { name: 'Documents' }) });
    await expect(documents.locator('.tauri-entry-name')).toHaveText(['Report.txt', 'Network.pdf']);
    expect(await listing.getByRole('button', { name: 'Report.txt' }).evaluate(card => card === window.recentCard)).toBe(true);
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(listing).toHaveAttribute('data-view', 'list');
    await page.getByRole('textbox', { name: 'Filter files' }).fill('report');
    await expect(listing.locator('.tauri-entry')).toHaveCount(1);
    await listing.getByRole('button', { name: 'Report.txt', exact: true }).dblclick();
    expect(await page.evaluate(() => window.recentOpened)).toEqual(['/other/Report.txt']);
});

test('Recent and Dashboard mutate selected entries by their real paths', async ({ page }) => {
    await page.addInitScript(() => {
        const files = [
            { name: 'Same.txt', path: '/source/a/Same.txt' },
            { name: 'Same.txt', path: '/source/b/Same.txt' },
            { name: 'Old.txt', path: '/source/b/Old.txt' }
        ];
        window.deleteParents = [];
        window.virtualLoads = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'recent_supported' || command === 'copy_supported' || command === 'delete_supported') return true;
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_recent' || command === 'list_dashboard') {
                window.virtualLoads++;
                return { entries: structuredClone(files), failures: [] };
            }
            if (command === 'rename_entry') {
                window.virtualRename = args;
                const entry = files.find(file => file.path === `${args.parent}/${args.sourceName}`);
                entry.name = args.newName;
                entry.path = `${args.parent}/${args.newName}`;
                return { path: entry.path, entry };
            }
            if (command === 'start_copy') {
                window.virtualMove = { sources: args.sources, destination: args.destination, moveSources: args.moveSources };
                const entry = files.find(file => file.path === args.sources[0]);
                const movedSources = [entry.path];
                entry.path = `${args.destination}/${entry.name}`;
                args.progress.onmessage({ phase: 'finished', entries: [entry], result: {
                    completed: [entry.name], movedSources, failures: [], conflicts: [], cancelled: false
                } });
                return '2';
            }
            if (command === 'start_delete') {
                window.deleteParents.push({ parent: args.parent, names: args.names });
                args.progress.onmessage({ phase: 'finished', result: {
                    completed: args.names, failures: [], cancelled: false, removed: args.names.length
                } });
                return '1';
            }
            return [];
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.getByRole('button', { name: 'Recent', exact: true }).click({ modifiers: ['Control'] });
    const oldFile = page.getByRole('button', { name: 'Old.txt', exact: true });
    await oldFile.click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Rename', exact: true }).click();
    const input = page.locator('.tauri-inline-rename input');
    await input.fill('New.txt');
    await input.press('Enter');
    const renamed = page.getByRole('button', { name: 'New.txt', exact: true });
    await expect(renamed).toBeVisible();
    expect(await page.evaluate(() => window.virtualRename)).toEqual({
        parent: '/source/b', sourceName: 'Old.txt', newName: 'New.txt'
    });
    await renamed.click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Cut', exact: true }).click();
    await expect(renamed).toHaveAccessibleDescription('Cut for move');
    await expect(page.getByRole('button', { name: 'Paste', exact: true })).toBeDisabled();

    await page.getByRole('tab', { name: '/home/test', exact: true }).click();
    await page.getByRole('button', { name: 'Dashboard', exact: true }).click();
    const same = page.getByRole('button', { name: 'Same.txt', exact: true });
    await same.first().click({ button: 'right' });
    await page.keyboard.press('Escape');
    await same.nth(1).click({ modifiers: ['Control'] });
    await page.keyboard.press('Shift+Delete');
    const dialog = page.getByRole('dialog', { name: 'Delete permanently?' });
    await expect(dialog).toContainText('2 selected items');
    await dialog.getByRole('button', { name: 'Delete Permanently', exact: true }).click();
    await expect(same).toHaveCount(0);
    await page.getByRole('tab', { name: 'Recent', exact: true }).click();
    await expect(same).toHaveCount(0);
    await expect(renamed).toBeVisible();
    const { deleteParents, virtualLoads } = await page.evaluate(() => ({
        deleteParents: window.deleteParents, virtualLoads: window.virtualLoads
    }));
    expect(deleteParents.sort((a, b) => a.parent.localeCompare(b.parent))).toEqual([
        { parent: '/source/a', names: ['Same.txt'] },
        { parent: '/source/b', names: ['Same.txt'] }
    ]);
    expect(virtualLoads).toBe(2);
    await page.getByRole('tab', { name: 'Dashboard', exact: true }).click();
    await page.getByRole('button', { name: 'Home', exact: true }).first().click();
    await page.getByRole('button', { name: 'Paste', exact: true }).click();
    await expect(renamed).toBeVisible();
    expect(await page.evaluate(() => window.virtualMove)).toEqual({
        sources: ['/source/b/New.txt'], destination: '/home/test', moveSources: true
    });
    await page.getByRole('tab', { name: 'Recent', exact: true }).click();
    await expect(renamed).toHaveCount(0);
});

test('Network Browse preserves the form and routes discovered shares', async ({ page }) => {
    await page.addInitScript(() => {
        window.browseCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_devices') return [{
                name: 'Public', path: '/mnt/public', kind: 'network', mounted: true,
                unmountId: 'smb://user@test/public/'
            }];
            if (command === 'browse_network') {
                window.browseCalls.push(args.server);
                if (!args.server) return [
                    { name: 'SERVER-PI3', address: 'smb://test/', server: true },
                    { name: 'OtherServer', address: 'smb://other/', server: true }
                ];
                if (args.server === 'smb://other/') throw new Error('Server offline');
                return new Promise(resolve => {
                    window.finishShares = () => resolve([
                        { name: 'Public', address: 'smb://test:445/public', server: false },
                        { name: 'Private', address: 'smb://test/private', server: false }
                    ]);
                });
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const remote = page.getByRole('group', { name: 'Remote', exact: true });
    const deviceGroup = page.getByRole('group', { name: 'Devices', exact: true });
    await expect(remote.getByRole('button', { name: 'Network', exact: true })).toBeVisible();
    expect((await remote.boundingBox()).y).toBeLessThan((await deviceGroup.boundingBox()).y);
    await remote.getByRole('button', { name: 'Network', exact: true }).click();
    const network = page.getByRole('region', { name: 'Network', exact: true });
    const address = network.getByLabel('Server Address');
    const password = network.getByLabel('Password (optional)', { exact: true });
    await address.fill('draft/share');
    await password.fill('draft password');
    const modes = network.locator('.tauri-network-tabs');
    await expect(modes).toBeHidden();
    expect(await page.evaluate(() => window.browseCalls)).toEqual([]);
    await modes.evaluate(element => { element.hidden = false; });
    const connect = network.getByRole('tab', { name: 'Connect', exact: true });
    const browse = network.getByRole('tab', { name: 'Browse', exact: true });
    await connect.focus();
    await page.keyboard.press('ArrowRight');
    await expect(browse).toBeFocused();
    await expect(browse).toHaveAttribute('aria-selected', 'true');
    await expect(network.getByRole('tabpanel', { name: 'Browse' })).toBeVisible();
    await expect(network.getByRole('button', { name: 'Refresh', exact: true })).toHaveCount(0);
    await expect(address).toBeHidden();
    await page.keyboard.press('Home');
    await expect(connect).toBeFocused();
    await expect(address).toHaveValue('draft/share');
    await expect(password).toHaveValue('draft password');

    await browse.click();
    await expect(network.getByRole('heading', { name: 'server-pi3', exact: true })).toBeVisible();
    await expect(network.getByRole('region', { name: 'server-pi3' })).toContainText('Looking for shares…');
    await expect(network.getByRole('region', { name: 'otherserver' })).toContainText('Server offline');
    expect(await page.evaluate(() => window.browseCalls)).toEqual([null, 'smb://test/', 'smb://other/']);

    await connect.click();
    await expect(address).toHaveValue('draft/share');
    const home = page.getByRole('tab', { name: '/home/test', exact: true });
    await home.click();
    await page.evaluate(() => window.finishShares());
    await expect(home).toHaveAttribute('aria-selected', 'true');
    await page.getByRole('tab', { name: 'Network', exact: true }).click();
    await expect(address).toHaveValue('draft/share');
    await browse.click();
    const privateShare = network.getByRole('button', { name: 'Private' });
    const publicShare = network.getByRole('button', { name: 'Public', exact: true });
    await page.setViewportSize({ width: 1200, height: 800 });
    await expect(privateShare).toHaveClass(/\bcard\b/);
    expect((await privateShare.boundingBox()).y).toBe((await publicShare.boundingBox()).y);
    await page.setViewportSize({ width: 580, height: 800 });
    expect((await privateShare.boundingBox()).y).toBeGreaterThan((await publicShare.boundingBox()).y);
    await page.setViewportSize({ width: 1200, height: 800 });
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await network.getByRole('button', { name: 'Sort by Name', exact: true }).click();
    await expect(network.getByRole('button', { name: 'Sort by Name, ascending' })).toBeVisible();
    expect((await privateShare.boundingBox()).y).toBeLessThan((await publicShare.boundingBox()).y);
    await network.getByRole('button', { name: 'Sort by Name, ascending' }).click();
    expect((await privateShare.boundingBox()).y).toBeGreaterThan((await publicShare.boundingBox()).y);
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('private');
    await expect(publicShare).toHaveCount(0);
    await filter.fill('');
    await expect(publicShare).toBeVisible();
    await privateShare.click();
    await expect(address).toHaveValue('smb://test/private');
    await expect(address).toBeFocused();
    await expect(password).toBeEmpty();
    await browse.click();
    await network.getByRole('button', { name: 'Public', exact: true }).click();
    await expect(page.getByRole('tab', { name: /\/mnt\/public/ })).toHaveAttribute('aria-selected', 'true');
});

test('Network connects, opens, and disconnects shares from a reusable tab', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' }));
    await page.setViewportSize({ width: 760, height: 520 });
    await page.addInitScript(() => {
        const path = '/run/user/1000/gvfs/smb-share:server=test,share=docs';
        window.connections = [];
        window.mountedShare = false;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_devices') return window.mountedShare
                ? [{ name: 'projects on test', path, kind: 'network', mounted: true, unmountId: 'smb://test/docs' }]
                : [];
            if (command === 'connect_network') {
                window.connections.push(args);
                if (args.password === 'wrong-password') throw new Error('Authentication failed. Check your username, password and domain.');
                if (args.address.startsWith('sftp:') || args.address === 'smb://test/offline') throw new Error('Server unavailable');
                window.mountedShare = true;
                return path;
            }
            if (command === 'unmount_device') {
                window.mountedShare = false;
                window.disconnectedShare = args.id;
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.getByRole('toolbar').getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('button', { name: 'Network', exact: true }).click();
    const network = page.getByRole('region', { name: 'Network', exact: true });
    await expect(network).toContainText('No connected shares');
    await expect(network.getByRole('tablist')).toHaveCount(0);
    const type = network.getByLabel('Connection Type');
    const server = network.getByLabel('Server Address');
    const fieldColors = field => field.evaluate(element => {
        const { backgroundColor, borderTopColor, color } = getComputedStyle(element);
        return { backgroundColor, borderTopColor, color };
    });
    for (const colorScheme of ['light', 'dark']) {
        await page.emulateMedia({ colorScheme });
        await expect(page.locator('html')).toHaveClass(new RegExp(`theme-${colorScheme}`));
        await page.getByRole('tab', { name: 'Settings', exact: true }).click();
        const settingsField = page.getByRole('region', { name: 'Settings', exact: true }).getByLabel('View', { exact: true });
        const palette = await fieldColors(settingsField);
        expect(palette.backgroundColor).toBe(colorScheme === 'dark' ? 'rgb(52, 52, 52)' : 'rgb(244, 244, 244)');
        await page.getByRole('tab', { name: 'Network', exact: true }).click();
        for (const field of [type, server, network.getByLabel('Username (optional)'), network.getByLabel('Password (optional)')]) {
            expect(await fieldColors(field)).toEqual(palette);
        }
    }
    await page.setViewportSize({ width: 1440, height: 800 });
    await expect(type).toHaveCSS('height', '25px');
    await expect(server).toHaveCSS('height', '25px');
    expect((await network.getByRole('tabpanel', { name: 'Connect' }).boundingBox()).width).toBeCloseTo((await network.boundingBox()).width - 40, 0);
    const wideType = await type.boundingBox();
    const wideServer = await server.boundingBox();
    const username = network.getByLabel('Username (optional)');
    const wideUser = await username.boundingBox();
    expect(wideUser.x).toBeGreaterThan(wideType.x + wideType.width);
    expect(wideUser.y).toBeCloseTo(wideType.y);
    expect(wideType.x).toBeCloseTo(wideServer.x);
    expect(wideType.y + wideType.height).toBeLessThan(wideServer.y);
    await page.setViewportSize({ width: 620, height: 520 });
    const narrowType = await type.boundingBox();
    const narrowServer = await server.boundingBox();
    expect((await username.boundingBox()).y).toBeGreaterThan(narrowServer.y + narrowServer.height);
    expect(narrowType.x).toBeCloseTo(narrowServer.x);
    expect(narrowType.y + narrowType.height).toBeLessThan(narrowServer.y);
    expect(narrowServer.x + narrowServer.width).toBeLessThan(620);
    await page.setViewportSize({ width: 760, height: 520 });
    await page.locator('.menu-item').filter({ has: page.locator('[data-action="connect"]') }).click();
    await page.locator('[data-action="connect"]').press('Enter');
    await expect(page.getByRole('tab', { name: 'Network', exact: true })).toHaveCount(1);
    await expect(network.getByLabel('Server Address')).toBeFocused();
    await expect(network.getByLabel('Save connection')).toBeChecked();
    await network.getByLabel('Save connection').uncheck();
    await network.getByLabel('Save connection').check();
    await expect(network.getByRole('button', { name: 'Import from Electron' })).toHaveCount(0);
    await network.getByLabel('Connection Type').selectOption('sftp');
    await expect(network.getByLabel('Use SSH key authentication')).toBeChecked();
    await network.getByLabel('Username (optional)').fill('test@example.org');
    await network.getByLabel('Server Address').fill('test:2222/folder');
    const connectionStatus = network.getByRole('status', { name: 'Connection status', exact: true });
    await network.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(connectionStatus).toHaveText('Could not connect: Server unavailable');
    await network.getByLabel('Connection Type').selectOption('smb');
    await network.getByLabel('Username (optional)').clear();
    await network.getByLabel('Server Address').fill('smb://user:secret@test/docs');
    await network.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(connectionStatus).toHaveText('Enter a valid server address and username.');
    await network.getByLabel('Server Address').fill('smb://test/offline');
    await network.getByLabel('Password (optional)').fill('temporary-password');
    await network.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(connectionStatus).toHaveText('Could not connect: Server unavailable');
    await expect(network.getByLabel('Password (optional)')).toBeEmpty();
    expect(await page.evaluate(() => localStorage.getItem('sfm.network.profiles'))).toBeNull();
    await network.getByLabel('Server Address').fill('smb://test/docs');
    await username.fill('DOMAIN\\Test User');
    await network.getByLabel('Password (optional)').fill('wrong-password');
    await network.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(connectionStatus).toHaveText('Could not connect: Authentication failed. Check your username, password and domain.');
    await expect(network.getByLabel('Password (optional)')).toBeEmpty();
    await expect(username).toHaveValue('DOMAIN\\Test User');
    await username.clear();
    await network.getByLabel('Password (optional)').fill('fixture-password');
    await network.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(connectionStatus).toHaveText('Connected.');
    expect(await page.evaluate(() => window.connections)).toEqual([
        { address: 'sftp://test%40example.org@test:2222/folder' },
        { address: 'smb://test/offline', password: 'temporary-password' },
        { address: 'smb://DOMAIN%5CTest%20User@test/docs', password: 'wrong-password' },
        { address: 'smb://test/docs', password: 'fixture-password' }
    ]);
    await expect(network.getByLabel('Password (optional)')).toBeEmpty();
    expect(await page.evaluate(() => JSON.parse(localStorage.getItem('sfm.network.profiles')))).toEqual({
        'smb://test/docs': false
    });
    await expect(network.getByText('smb://test/docs', { exact: true })).toBeVisible();
    const shareRow = network.getByRole('listitem').filter({ hasText: 'projects on test' });
    expect((await shareRow.boundingBox()).height).toBeLessThanOrEqual(40);
    const remote = page.getByRole('group', { name: 'Remote', exact: true });
    const devices = page.getByRole('group', { name: 'Devices', exact: true });
    await expect(remote.getByRole('button', { name: 'projects on test', exact: true })).toBeVisible();
    await expect(remote.getByRole('button', { name: 'Unmount projects on test', exact: true }).locator('.bi-eject-fill')).toBeVisible();
    await remote.getByRole('button', { name: 'projects on test', exact: true }).click({ button: 'right' });
    const shareMenu = page.getByRole('menu', { name: 'Location actions' });
    await expect(shareMenu.getByRole('menuitem', { name: 'Unmount', exact: true })).toBeEnabled();
    await expect(shareMenu.getByRole('menuitem', { name: 'Eject', exact: true })).toHaveCount(0);
    await shareMenu.getByRole('menuitem', { name: 'Unmount', exact: true }).hover();
    await network.getByRole('heading', { name: 'Connect to Server' }).hover();
    await expect(shareMenu).toBeHidden();
    await expect(devices.getByRole('button', { name: 'projects on test', exact: true })).toHaveCount(0);
    await network.getByRole('button', { name: 'Open projects on test', exact: true }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/run/user/1000/gvfs/smb-share:server=test,share=docs');
    await expect(page.locator('.breadcrumbs').getByRole('button', { name: 'projects on test', exact: true })).toBeVisible();
    await page.getByRole('tab', { name: 'Network', exact: true }).click();
    await network.getByRole('button', { name: 'Disconnect projects on test', exact: true }).click();
    await expect(network).toContainText('No connected shares');
    expect(await page.evaluate(() => window.disconnectedShare)).toBe('smb://test/docs');
});

test('sidebar shortcut highlights match device rounding on hover and selection', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') return [{ name: 'USB', path: '/mnt/usb', kind: 'disk', mounted: true }];
            if (command === 'list_directory') return { entries: [], failures: [] };
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-device-row')).toHaveCount(1);
    const shortcut = page.locator('.sidebar .tauri-place').filter({ hasText: 'Home' }).first();
    await shortcut.hover();
    await expect(shortcut).toHaveCSS('border-radius', '5px');
    const highlight = await shortcut.evaluate(element => getComputedStyle(element).backgroundColor);
    expect(highlight).not.toBe('rgba(0, 0, 0, 0)');
    await shortcut.click();
    await page.locator('.titlebar').hover();
    await expect(shortcut).toHaveAttribute('aria-current', 'page');
    await expect(shortcut).toHaveCSS('border-radius', '5px');
    await expect(shortcut).toHaveCSS('background-color', highlight);
    await expect(page.locator('.tauri-device-row').first()).toHaveCSS('border-radius', '5px');
});

test('Devices updates mounted and unmounted rows after batched device events and on focus', async ({ page }) => {
    await page.addInitScript(() => {
        const callbacks = new Map();
        window.deviceCalls = 0;
        window.deviceRows = [
            { name: 'File System', path: '/', mounted: true },
            { name: '<USB>', path: '/media/usb', mounted: true, kind: 'disk' },
            { name: 'Duplicate', path: '/media/usb', mounted: true, kind: 'disk' },
            { name: '<USB>', path: '/media/usb2', mounted: true, kind: 'disk' },
            { name: 'Phone', mounted: false, kind: 'phone' }
        ];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') {
                window.deviceCalls++;
                return window.deviceRows;
            }
            if (command === 'plugin:event|listen' && args.event === 'devices-changed') {
                window.notifyDevices = () => callbacks.get(args.handler)({ event: args.event, payload: null, id: 1 });
                return 1;
            }
            if (command === 'list_directory') return {
                entries: args.path === '/media/usb' ? [{ name: 'USB.txt', path: '/media/usb/USB.txt' }] : [],
                failures: []
            };
            return null;
        } } };
        window.__TAURI_INTERNALS__.transformCallback = callback => {
            const id = callbacks.size + 1;
            callbacks.set(id, callback);
            return id;
        };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const devices = page.getByRole('group', { name: 'Devices', exact: true });
    await expect(devices.getByRole('button')).toHaveCount(3);
    await expect(devices.getByRole('button', { name: '<USB>', exact: true })).toHaveCount(2);
    const phone = devices.getByRole('button', { name: 'Phone', exact: true });
    await expect(phone).toBeDisabled();
    await expect(phone).toHaveAttribute('title', 'Not mounted');
    const mounted = devices.getByRole('button', { name: '<USB>', exact: true }).first();
    await mounted.click();
    await expect(page.locator('.tauri-entry-name')).toHaveText('USB.txt');
    await expect(mounted).toHaveAttribute('aria-current', 'page');
    await devices.getByRole('button', { name: '<USB>', exact: true }).last().click({ modifiers: ['Control'] });
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/media/usb2');
    const original = page.getByRole('tab', { name: '/media/usb', exact: true });
    await expect(original).toBeVisible();
    await original.click();
    const previousCalls = await page.evaluate(() => {
        window.deviceRows = window.deviceRows.filter(device => device.name === 'Phone');
        window.notifyDevices();
        window.notifyDevices();
        window.notifyDevices();
        return window.deviceCalls;
    });
    await expect(devices.getByRole('button')).toHaveCount(1);
    expect(await page.evaluate(() => window.deviceCalls)).toBe(previousCalls + 1);
    await expect(phone).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Device unavailable' })).toBeVisible();
    await expect(page.locator('.tauri-entry')).toHaveCount(0);
    await page.evaluate(() => {
        window.deviceRows = [];
        window.dispatchEvent(new Event('focus'));
    });
    await expect(devices).toHaveText('No devices found');
});

test('disk-space probes coalesce, ignore removed devices, and retry after cooldown', async ({ page }) => {
    await page.clock.install();
    await page.addInitScript(() => {
        window.device = { name: 'USB', path: '/media/usb', mounted: true };
        window.probes = [];
        window.listCalls = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') {
                window.listCalls++;
                return window.device ? [window.device] : [];
            }
            if (command === 'device_disk_space') {
                if (args.path === '/' || args.path === '/home/test') return { total: 4096, available: 2048 };
                return new Promise((resolve, reject) => window.probes.push({ resolve, reject }));
            }
            if (command === 'list_directory') return { entries: [], failures: [] };
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const devices = page.getByRole('group', { name: 'Devices' });
    const usb = devices.getByRole('button', { name: 'USB' });
    const refresh = async () => {
        const before = await page.evaluate(() => {
            window.dispatchEvent(new Event('focus'));
            return window.listCalls;
        });
        await page.clock.runFor(150);
        await expect.poll(() => page.evaluate(() => window.listCalls)).toBeGreaterThan(before);
    };

    await expect(page.getByRole('button', { name: 'File System' })).toHaveAccessibleDescription('2.0 kB free of 4.0 kB');
    await expect(usb).toHaveAccessibleDescription('Checking disk space…');
    await refresh();
    expect(await page.evaluate(() => window.probes.length)).toBe(1);
    await page.evaluate(() => { window.device = null; });
    await refresh();
    await expect(usb).toHaveCount(0);
    await page.evaluate(() => { window.device = { name: 'USB', path: '/media/usb', mounted: true }; });
    await refresh();
    await page.evaluate(() => window.probes[0].resolve({ total: 4096, available: 4096 }));
    await expect(usb).toHaveAccessibleDescription('Checking disk space…');

    await page.evaluate(() => window.probes[1].reject(new Error('Probe timed out.')));
    await expect(usb).toHaveAccessibleDescription('Disk space unavailable');
    await refresh();
    expect(await page.evaluate(() => window.probes.length)).toBe(2);
    await page.clock.fastForward(30_000);
    await refresh();
    await page.evaluate(() => window.probes[2].resolve({ total: 4096, available: 0 }));
    await expect(usb).toHaveAccessibleDescription('0 bytes free of 4.0 kB');
    await page.clock.fastForward(30_000);
    await refresh();
    await page.evaluate(() => window.probes[3].reject(new Error('Probe timed out.')));
    await expect(usb).toHaveAccessibleDescription('0 bytes free of 4.0 kB');
    await expect(usb.locator('progress')).toHaveJSProperty('value', 100);
});

test('disk-usage bars follow the Electron color thresholds', async ({ page }) => {
    await page.addInitScript(() => {
        const usages = [0, 70, 71, 80, 81, 100];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') return usages.map(used => ({
                name: `Disk ${used}`, path: `/media/${used}`, mounted: true
            }));
            if (command === 'device_disk_space' && args.path !== '/') {
                return { total: 100, available: 100 - Number(args.path.split('/').at(-1)) };
            }
            if (command === 'list_directory') return { entries: [], failures: [] };
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const devices = page.getByRole('group', { name: 'Devices' });
    for (const [used, color] of [[0, '#a9bdf4'], [70, '#a9bdf4'], [71, '#f4d03f'],
        [80, '#f4d03f'], [81, '#e74c3c'], [100, '#e74c3c']]) {
        const bar = devices.getByRole('button', { name: `Disk ${used}`, exact: true }).locator('progress');
        await expect(bar).toBeVisible();
        expect(await bar.evaluate(node => node.value)).toBeCloseTo(used);
        expect(await bar.evaluate(node => getComputedStyle(node).getPropertyValue('--usage-color').trim())).toBe(color);
    }
    const disk = devices.getByRole('button', { name: 'Disk 70', exact: true });
    await expect(disk).toHaveAttribute('title', '/media/70\n30 Bytes free of 100 Bytes');
    await expect(disk).toHaveAccessibleDescription('30 Bytes free of 100 Bytes');
    await expect(disk.locator('.tauri-device-space')).toBeHidden();
    await expect(page.getByRole('button', { name: 'File System' }).locator('progress')).toBeHidden();
    await page.keyboard.press('Control+b');
    await expect(disk.locator('progress')).toBeHidden();
    await expect(disk.locator('.bi-hdd')).toBeVisible();
    await page.keyboard.press('Control+b');
    await expect(disk.locator('progress')).toBeVisible();
});

test('device context menus offer Format only for volumes with a formatter', async ({ page }) => {
    await page.addInitScript(() => {
        window.formatCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'list_devices') return [
                { name: 'USB', kind: 'disk', mounted: false, formatId: 'usb:fixture' },
                { name: 'Network share', kind: 'network', mounted: true, path: 'smb://test/share', unmountId: 'smb://test/share' },
                { name: 'Internal', kind: 'disk', mounted: true, path: '/internal' }
            ];
            if (command === 'format_device') {
                window.formatCalls.push(args.id);
                throw new Error('Device was removed.');
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const menu = page.getByRole('menu', { name: 'Location actions' });
    const format = menu.getByRole('menuitem', { name: 'Format…', exact: true });
    for (const name of ['Internal', 'Network share']) {
        await page.getByRole('button', { name, exact: true }).click({ button: 'right' });
        await expect(menu).toBeVisible();
        await expect(format).toHaveCount(0);
        await page.keyboard.press('Escape');
    }
    await page.getByRole('button', { name: 'USB', exact: true }).press('Shift+F10');
    await format.press('Enter');
    await expect(menu).toBeHidden();
    await expect(page.locator('.footer .msg')).toHaveText('Could not open the formatter for USB: Device was removed.');
    expect(await page.evaluate(() => window.formatCalls)).toEqual(['usb:fixture']);
});

for (const commandName of ['unmount_device', 'eject_device']) {
    test(`Eject via ${commandName} invalidates mounted tabs and drops a delayed subfolder listing`, async ({ page }) => {
        await page.addInitScript(commandName => {
            window.deviceRows = [
                {
                    name: 'USB', path: '/media/usb', mounted: true, unmountId: 'file:///media/usb',
                    ejectId: commandName === 'eject_device' ? 'file:///media/usb' : null
                },
                { name: 'Other USB', path: '/media/usb2', mounted: true },
                { name: 'Optical', kind: 'disk', mounted: false, ejectId: '/dev/sr0:media' }
            ];
            window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
                if (command === 'home_directory') return '/home/test';
                if (command === 'filesystem_root') return '/';
                if (command === 'list_devices') return window.deviceRows;
                if (command === commandName) {
                    if (args.id !== 'file:///media/usb') throw new Error('Wrong device identity.');
                    return new Promise((resolve, reject) => {
                        window.failUnmount = () => reject(new Error('Device is busy.'));
                        window.finishUnmount = () => {
                            window.deviceRows = window.deviceRows.filter(device => device.name !== 'USB');
                            resolve();
                        };
                    });
                }
                if (command === 'list_directory') {
                    if (args.path === '/media/usb') return {
                        entries: [{ name: 'Sub', path: '/media/usb/sub', isDirectory: true }], failures: []
                    };
                    if (args.path === '/media/usb/sub') return new Promise(resolve => { window.finishUsbList = resolve; });
                    return { entries: [], failures: [] };
                }
                return null;
            } } };
        }, commandName);
        await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
        const devices = page.getByRole('group', { name: 'Devices' });
        await devices.getByRole('button', { name: 'USB', exact: true }).click();
        await expect(page.locator('.tauri-entry-name')).toHaveText('Sub');
        await page.keyboard.press('Control+t');
        await page.locator('.tauri-entry-name').click();
        await expect.poll(() => page.evaluate(() => typeof window.finishUsbList)).toBe('function');
        await page.keyboard.press('Control+Shift+Tab');
        await expect(page.locator('.tauri-entry-name')).toHaveText('Sub');
        const eject = devices.getByRole('button', { name: 'Eject USB', exact: true });
        await expect(devices.getByRole('button', { name: 'Unmount USB', exact: true })).toHaveCount(0);
        await expect(devices.getByRole('button', { name: 'Eject Other USB' })).toHaveCount(0);
        await expect(devices.getByRole('button', { name: 'Eject Optical' })).toBeEnabled();
        await eject.focus();
        await eject.press('Enter');
        await expect(devices.getByRole('button', { name: 'Ejecting USB…' })).toBeDisabled();
        await page.evaluate(() => window.failUnmount());
        await expect(page.locator('.footer .msg')).toHaveText('Could not eject USB: Device is busy.');
        const usb = devices.getByRole('button', { name: 'USB', exact: true });
        await usb.press('Shift+F10');
        const menu = page.getByRole('menu', { name: 'Location actions' });
        await expect(menu.getByRole('menuitem', { name: 'Unmount', exact: true })).toHaveCount(0);
        await menu.getByRole('menuitem', { name: 'Eject', exact: true }).click();
        await expect(menu).toBeHidden();
        await expect(devices.getByRole('button', { name: 'Ejecting USB…' })).toBeDisabled();
        await page.evaluate(() => window.finishUnmount());
        await expect(eject).toHaveCount(0);
        const unavailable = page.getByRole('heading', { name: 'Device unavailable' });
        await expect(unavailable).toBeVisible();
        await expect(page.locator('.tauri-entry')).toHaveCount(0);
        await expect(page.getByRole('button', { name: 'Copy', exact: true })).toBeDisabled();
        await page.evaluate(() => window.finishUsbList({
            entries: [{ name: 'Stale.txt', path: '/media/usb/sub/Stale.txt' }], failures: []
        }));
        await page.keyboard.press('Control+Tab');
        await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/media/usb/sub');
        await expect(unavailable).toBeVisible();
        await expect(page.locator('.tauri-entry')).toHaveCount(0);
        await devices.getByRole('button', { name: 'Other USB', exact: true }).click();
        await expect(page.getByRole('heading', { name: 'This folder is empty' })).toBeVisible();
        await page.evaluate(() => {
            window.deviceRows = [...window.deviceRows, { name: 'USB', path: '/media/usb', mounted: true }];
            window.dispatchEvent(new Event('focus'));
        });
        await expect(devices.getByRole('button', { name: 'USB', exact: true })).toBeVisible();
        await page.keyboard.press('Control+Shift+Tab');
        await page.getByRole('button', { name: 'Retry', exact: true }).click();
        await expect(page.locator('.tauri-entry-name')).toHaveText('Sub');
    });
}

test('a saved phone name labels the Devices list and breadcrumbs', async ({ page }) => {
    const rendererOrigin = 'http://127.0.0.1:4173';
    const phonePath = '/run/user/1000/gvfs/mtp:host=Android';
    await page.route(`${rendererOrigin}/**`, route => route.fulfill({
        path: path.join(__dirname, '../frontend', new URL(route.request().url()).pathname)
    }));
    await page.addInitScript(phonePath => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'load_config') return { 'sfm.deviceLabels': JSON.stringify({ [phonePath]: 'Samsung S21' }) };
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') return [{ name: 'SAMSUNG Android', path: phonePath, mounted: true, kind: 'phone' }];
            if (command === 'list_directory') return { entries: [], failures: [] };
            return null;
        } } };
    }, phonePath);
    await page.goto(`${rendererOrigin}/renderer/index.html`);
    await page.getByRole('group', { name: 'Devices' }).getByRole('button', { name: 'Samsung S21', exact: true }).click();
    const crumb = page.locator('.breadcrumbs').getByRole('button', { name: 'Samsung S21', exact: true });
    await expect(crumb).toHaveAttribute('title', phonePath);
});

test('startup shows the full interrupted operation recovery paths as literal text', async ({ page }) => {
    const origin = 'http://127.0.0.1:4173';
    const report = 'Could not restore /home/test/<selected>. Review /home/test/.efm-delete-1-0/<selected>.';
    await page.route(`${origin}/**`, route => route.fulfill({
        path: path.join(__dirname, '../frontend', new URL(route.request().url()).pathname)
    }));
    await page.addInitScript(report => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'load_config') return {};
            if (command === 'recover_interrupted_deletes') return [report];
            if (command === 'list_directory') return { entries: [], failures: [] };
            return [];
        } } };
    }, report);
    await page.goto(`${origin}/renderer/index.html`);
    const dialog = page.getByRole('dialog', { name: 'Interrupted File Operations' });
    await expect(dialog.getByRole('listitem')).toHaveText(report);
    await expect(dialog.locator('selected')).toHaveCount(0);
    await expect(dialog.getByRole('button', { name: 'Close' })).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await expect(page.getByRole('heading', { name: 'This folder is empty' })).toBeVisible();
});

test('an initially empty Android root retries storage without blocking navigation', async ({ page }) => {
    const phonePath = '/run/user/1000/gvfs/mtp:host=Android';
    await page.clock.install();
    await page.addInitScript(phonePath => {
        window.phoneCalls = 0;
        window.phoneReady = false;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') return [{ name: 'Android', path: phonePath, mounted: true, kind: 'phone' }];
            if (command === 'list_directory') {
                if (args.path === phonePath) {
                    window.phoneCalls++;
                    return { entries: window.phoneReady ? [{
                        name: 'Internal storage', path: `${phonePath}/Internal storage`, isDirectory: true
                    }] : [], failures: [] };
                }
                return { entries: [], failures: [] };
            }
            return null;
        } } };
    }, phonePath);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const phone = page.getByRole('group', { name: 'Devices' }).getByRole('button', { name: 'Android' });
    const waiting = page.getByRole('heading', { name: 'Waiting for phone storage' });
    await phone.click();
    const phoneCrumb = page.locator('.breadcrumbs').getByRole('button', { name: 'Android', exact: true });
    await expect(phoneCrumb).toHaveAttribute('title', phonePath);
    await expect(waiting).toBeVisible();
    await page.evaluate(() => { window.phoneReady = true; });
    await page.clock.runFor(300);
    await expect(page.getByRole('button', { name: 'Internal storage' })).toBeVisible();
    await page.locator('.tauri-entry-name').click();
    await expect(page.getByRole('heading', { name: 'This folder is empty' })).toBeVisible();
    await expect(phoneCrumb).toBeVisible();

    await page.evaluate(() => { window.phoneReady = false; });
    await phone.click();
    await expect(waiting).toBeVisible();
    const requests = await page.evaluate(() => window.phoneCalls);
    await page.locator('.sidebar').getByRole('button', { name: 'Home', exact: true }).click();
    await page.clock.runFor(6000);
    expect(await page.evaluate(() => window.phoneCalls)).toBe(requests);
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');

    await phone.click();
    await expect(waiting).toBeVisible();
    await page.clock.runFor(6000);
    await expect(page.getByRole('heading', { name: 'Phone storage unavailable' })).toBeVisible();
    await expect(page.getByText('Unlock your phone and select File transfer', { exact: false })).toBeVisible();
    await page.evaluate(() => { window.phoneReady = true; });
    await page.getByRole('button', { name: 'Retry', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Internal storage' })).toBeVisible();
});

test('mountable devices support retry and open only in the originating location', async ({ page }) => {
    const phonePath = '/run/user/1000/gvfs/mtp:host=Android';
    await page.addInitScript(phonePath => {
        window.mountCalls = [];
        window.phoneMounted = false;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') return [{
                name: 'Android', kind: 'phone', mounted: window.phoneMounted,
                path: window.phoneMounted ? phonePath : null, mountId: window.phoneMounted ? null : 'mtp://Android/'
            }];
            if (command === 'mount_device') {
                window.mountCalls.push(args.id);
                return new Promise((resolve, reject) => {
                    window.finishMount = () => { window.phoneMounted = true; resolve(phonePath); };
                    window.failMount = reject;
                });
            }
            if (command === 'list_directory') return { entries: args.path === phonePath ? [{
                name: 'Internal storage', path: phonePath + '/Internal storage', isDirectory: true
            }] : [], failures: [] };
            return null;
        } } };
    }, phonePath);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const devices = page.getByRole('group', { name: 'Devices' });
    const phone = devices.getByRole('button', { name: 'Android', exact: true });
    const mounting = devices.getByRole('button', { name: 'Android (mounting…)', exact: true });
    await expect(phone).toBeEnabled();
    expect(await page.evaluate(() => window.mountCalls)).toEqual([]);
    await phone.click({ button: 'right' });
    await page.getByRole('menu', { name: 'Location actions' }).getByRole('menuitem', { name: 'Mount', exact: true }).click();
    await expect(mounting).toBeDisabled();
    await page.evaluate(() => window.failMount(new Error('Unlock the phone first.')));
    await expect(page.locator('.footer .msg')).toHaveText('Could not mount Android: Unlock the phone first.');
    await expect(phone).toBeEnabled();
    await phone.click();
    await expect(mounting).toBeDisabled();
    await page.evaluate(() => window.failMount(new Error('KDE is using this phone.')));
    await expect(page.locator('.footer .msg')).toHaveText('Could not mount Android: KDE is using this phone.');
    await expect(phone).toBeEnabled();
    await phone.click({ modifiers: ['Control'] });
    await page.evaluate(() => window.failMount(new Error('Unable to open MTP device “001,028”')));
    await expect(mounting).toBeDisabled();
    await expect.poll(() => page.evaluate(() => window.mountCalls.length)).toBe(4);
    await page.evaluate(() => window.finishMount());
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName(phonePath);
    await expect(page.getByRole('tab', { name: '/home/test', exact: true })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Internal storage' })).toBeVisible();

    await page.evaluate(() => {
        window.phoneMounted = false;
        window.dispatchEvent(new Event('focus'));
    });
    await expect(phone).toHaveAttribute('title', 'Mount device');
    await phone.click({ modifiers: ['Control'] });
    await expect(mounting).toBeDisabled();
    await page.locator('.sidebar').getByRole('button', { name: 'Home', exact: true }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
    await page.evaluate(() => window.finishMount());
    await expect(phone).toHaveAttribute('title', phonePath);
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
    await expect(page.getByRole('tab')).toHaveCount(2);
    expect(await page.evaluate(() => window.mountCalls)).toEqual(Array(5).fill('mtp://Android/'));
});

test('date groups match the Electron layout and respond to filtering and view changes', async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1440, height: 720 });
    await page.emulateMedia({ colorScheme: 'dark' });
    await page.addInitScript(() => {
        const now = new Date();
        const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1, 12);
        const today = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12);
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return ['Documents', 'Downloads', 'Music', 'Pictures', 'Videos']
                .map(name => ({ name, path: `/home/test/${name}` }));
            if (command === 'list_directory') return { entries: [
                { name: 'Today folder', path: '/today', isDirectory: true, contentType: 'inode/directory', mtime: today.getTime() / 1000 },
                { name: 'Yesterday folder', path: '/yesterday', isDirectory: true, contentType: 'inode/directory', mtime: yesterday.getTime() / 1000 },
                { name: 'Old folder', path: '/old', isDirectory: true, contentType: 'inode/directory', mtime: 1 }
            ], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(3);
    await chooseToolbarViewOption(page, 'Group By', 'Date Modified');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Today', 'Yesterday', 'A long time ago']);
    await page.screenshot({ path: testInfo.outputPath('grouped-layout.png') });
    await page.setViewportSize({ width: 760, height: 520 });
    await page.screenshot({ path: testInfo.outputPath('grouped-layout-minimum.png') });
    const layout = await page.locator('.tauri-directory').boundingBox();
    const sidebar = await page.locator('.sidebar').boundingBox();
    const pane = await page.locator('.main').boundingBox();
    const workspace = await page.locator('.tauri-workspace').boundingBox();
    expect(layout.x).toBeGreaterThanOrEqual(sidebar.x + sidebar.width);
    expect(layout.x + layout.width).toBeLessThanOrEqual(760);
    expect(workspace.y + workspace.height - pane.y - pane.height).toBe(2);
    expect(pane.y + pane.height).toBe(sidebar.y + sidebar.height);
    await page.setViewportSize({ width: 1440, height: 720 });
    await page.getByRole('textbox', { name: 'Filter files' }).fill('yesterday');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Yesterday']);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Yesterday folder');
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(page.locator('.tauri-group-items')).toHaveClass(/list_view/);
    await chooseToolbarViewOption(page, 'Group By', 'None');
    await expect(page.locator('.tauri-group-heading')).toHaveCount(0);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Yesterday folder');
});

test('type and size groups follow Electron categories and visible entries', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: [
                { name: 'Folder', path: '/folder', isDirectory: true, contentType: 'inode/directory' },
                { name: 'Photo', path: '/photo', contentType: 'image/png', size: 1048575 },
                { name: 'Song', path: '/song', contentType: 'audio/flac', size: 1048576 },
                { name: 'Film', path: '/film', contentType: 'video/mp4', size: 16777216 },
                { name: 'Report', path: '/report', contentType: 'application/pdf', size: 134217728 },
                { name: 'Archive', path: '/archive', contentType: 'application/zip' },
                { name: 'App', path: '/app', contentType: 'application/x-msdownload', size: -1 },
                { name: '.Other', path: '/other', contentType: 'application/octet-stream', size: 0, isHidden: true }
            ], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(8);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Folders', 'Images', 'Audio', 'Video', 'Documents', 'Archives', 'Applications', 'Other']);
    await page.getByRole('button', { name: 'Hide Hidden Files' }).click();
    await expect(page.locator('.tauri-group-heading')).toHaveCount(7);
    await chooseToolbarViewOption(page, 'Group By', 'Size');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Folders', 'Tiny', 'Small', 'Medium', 'Large', 'Unknown Size']);
    await expect(page.locator('.tauri-group').filter({ has: page.getByText('Tiny', { exact: true }) }).locator('.tauri-entry-name')).toHaveText('Photo');
    await expect(page.locator('.tauri-group').filter({ has: page.getByText('Unknown Size', { exact: true }) }).locator('.tauri-entry-name')).toHaveText(['Archive', 'App']);
    await page.getByRole('textbox', { name: 'Filter files' }).fill('song');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Small']);
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(page.locator('.tauri-group-items')).toHaveClass(/list_view/);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Song');
    await page.locator('[data-action="group-type"]').dispatchEvent('click');
    await expectToolbarViewOption(page, 'Group By', 'Type');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Audio']);
});

test('sorting retains folder and hidden partitions in grouped and plain views', async ({ page }) => {
    const rendererOrigin = 'http://127.0.0.1:4173';
    await page.route(`${rendererOrigin}/**`, route => route.fulfill({
        path: path.join(__dirname, '../frontend', new URL(route.request().url()).pathname)
    }));
    await page.addInitScript(() => {
        const configKey = 'native-view-config';
        const config = JSON.parse(sessionStorage.getItem(configKey) || 'null') || {
            'sfm.view.listColumns': JSON.stringify(['name', 'size', 'mtime', 'ctime', 'atime'])
        };
        window.__TAURI__ = { core: { invoke: async (command, args) => {
            if (command === 'load_config') return config;
            if (command === 'recover_interrupted_deletes') return [];
            if (command === 'save_config') {
                config[args.key] = args.value;
                sessionStorage.setItem(configKey, JSON.stringify(config));
                return;
            }
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: [
                { name: 'B folder', path: '/b', isDirectory: true, mtime: 10, ctime: 20, atime: 5, size: 20 },
                { name: 'A folder', path: '/a', isDirectory: true, mtime: 30, ctime: 10, atime: 15, size: 10 },
                { name: 'A file', path: '/afile', contentType: 'image/png', mtime: 10, ctime: -1, atime: 0, size: 10 },
                { name: 'Z file', path: '/zfile', contentType: 'image/jpeg', mtime: 30, ctime: 20, size: 20 },
                { name: '.hidden', path: '/hidden', contentType: 'image/png', isHidden: true, mtime: 99, size: 1 }
            ], failures: [] };
            if (command === 'folder_size') return args.path === '/a' ? 10 : 20;
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(`${rendererOrigin}/renderer/index.html`);
    const names = page.locator('.tauri-entry-name');
    await expect(names).toHaveText(['A folder', 'B folder', 'Z file', 'A file', '.hidden']);
    await chooseToolbarViewOption(page, 'Sort By', 'ctime:asc');
    await expect(names).toHaveText(['A folder', 'B folder', 'A file', 'Z file', '.hidden']);
    await chooseToolbarViewOption(page, 'Sort By', 'name:asc');
    await expect(names).toHaveText(['A folder', 'B folder', 'A file', 'Z file', '.hidden']);
    await chooseToolbarViewOption(page, 'Sort By', 'name:desc');
    await expect(names).toHaveText(['B folder', 'A folder', 'Z file', 'A file', '.hidden']);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Folders', 'Images']);
    await expect(names).toHaveText(['B folder', 'A folder', 'Z file', 'A file', '.hidden']);
    await chooseToolbarViewOption(page, 'Sort By', 'size:asc');
    await expect(names).toHaveText(['A folder', 'B folder', 'A file', 'Z file', '.hidden']);
    await page.getByRole('button', { name: 'List View' }).click();
    await page.getByRole('button', { name: 'Sort by Changed', exact: true }).click();
    await expectToolbarViewOption(page, 'Sort By', 'ctime:asc');
    await page.getByRole('button', { name: 'Sort by Changed, ascending', exact: true }).click();
    await expect(names).toHaveText(['B folder', 'A folder', 'Z file', 'A file', '.hidden']);
    await page.getByRole('button', { name: 'Sort by Accessed', exact: true }).click();
    await expect(names).toHaveText(['B folder', 'A folder', 'A file', 'Z file', '.hidden']);
    await page.getByRole('button', { name: 'Sort by Accessed, ascending', exact: true }).click();
    await expect(names).toHaveText(['A folder', 'B folder', 'A file', 'Z file', '.hidden']);
    await expect.poll(() => page.evaluate(() => JSON.parse(sessionStorage.getItem('native-view-config'))['sfm.view.sort'])).toBe('atime:desc');
    await page.reload();
    await expectToolbarViewOption(page, 'Sort By', 'atime:desc');
    await expectToolbarViewOption(page, 'Group By', 'Type');
    await expect(names).toHaveText(['A folder', 'B folder', 'A file', 'Z file', '.hidden']);
    await page.getByRole('button', { name: /^Sort by Name/ }).click();
    await expectToolbarViewOption(page, 'Sort By', 'name:asc');
    await page.getByRole('button', { name: /^Sort by Name/ }).click();
    await expectToolbarViewOption(page, 'Sort By', 'name:desc');
    await expect(names).toHaveText(['B folder', 'A folder', 'Z file', 'A file', '.hidden']);
    await page.getByRole('textbox', { name: 'Filter files' }).fill('file');
    await expect(page.locator('.tauri-group-heading')).toHaveText(['Images']);
    await expect(names).toHaveText(['Z file', 'A file']);
});

test('view preferences survive reload and update another window', async ({ page, context }) => {
    await context.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: [
                { name: 'Report', path: '/report', contentType: 'text/plain', size: 20, mtime: 10 },
                { name: '.secret', path: '/secret', contentType: 'text/plain', isHidden: true, size: 1, mtime: 20 }
            ], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    const url = pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href;
    await page.goto(url);
    await expect(page.locator('.tauri-entry')).toHaveCount(2);
    await page.getByRole('button', { name: 'Hide Hidden Files' }).click();
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await chooseToolbarViewOption(page, 'Sort By', 'name:desc');
    await page.getByRole('button', { name: 'List View' }).click();
    await page.reload();
    await expect(page.getByRole('button', { name: 'Show Hidden Files' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Grid View' })).toBeVisible();
    await expectToolbarViewOption(page, 'Group By', 'Type');
    await expectToolbarViewOption(page, 'Sort By', 'name:desc');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Report');

    const other = await context.newPage();
    await other.goto(url);
    await expect(other.locator('.tauri-entry-name')).toHaveText('Report');
    await other.getByRole('button', { name: 'Show Hidden Files' }).click();
    await expect(page.locator('.tauri-entry')).toHaveCount(2);
    await expect(page.getByRole('button', { name: 'Hide Hidden Files' })).toBeVisible();
    await chooseToolbarViewOption(other, 'Group By', 'None');
    await expectToolbarViewOption(page, 'Group By', 'None');
});

test('invalid saved view preferences fall back without breaking startup', async ({ page }) => {
    await page.addInitScript(() => {
        localStorage.setItem('sfm.view.showHidden', 'invalid');
        localStorage.setItem('sfm.view.layout', 'invalid');
        localStorage.setItem('sfm.view.groupBy', 'invalid');
        localStorage.setItem('sfm.view.sort', 'invalid');
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: [], failures: [] };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByText('This folder is empty')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Hide Hidden Files' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'List View' })).toBeVisible();
    await expectToolbarViewOption(page, 'Group By', 'None');
    await expectToolbarViewOption(page, 'Sort By', 'mtime:desc');
});

test('filter and location navigation remain scoped to the active tab', async ({ page }) => {
    await page.addInitScript(() => {
        const listings = {
            '/home/test': [
                { name: 'Documents', path: '/home/test/Documents', isDirectory: true },
                { name: 'Report.txt', path: '/home/test/Report.txt', isDirectory: false },
                { name: '.hidden', path: '/home/test/.hidden', isDirectory: false, isHidden: true }
            ],
            '/home/test/Documents': [
                { name: 'Notes.txt', path: '/home/test/Documents/Notes.txt', isDirectory: false }
            ]
        };
        window.__TAURI__ = {
            core: {
                invoke: async (command, args = {}) => {
                    if (command === 'home_directory') return '/home/test';
                    if (command === 'filesystem_root') return '/';
                    if (command === 'parent_directory') return '/home/test';
                    if (command === 'list_directory') {
                        if (!listings[args.path]) throw new Error('Missing fixture');
                        return { entries: listings[args.path], failures: [] };
                    }
                    throw new Error(`Unexpected command: ${command}`);
                }
            }
        };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);

    const filter = page.getByRole('textbox', { name: 'Filter files' });
    const entries = page.locator('.tauri-entry');
    await expect(entries).toHaveCount(3);
    await entries.filter({ hasText: 'Documents' }).focus();
    await page.keyboard.press('r');
    await expect(filter).toBeFocused();
    await expect(filter).toHaveText('r');
    await page.keyboard.type('eport');
    await expect(filter).toHaveText('report');
    await expect(entries).toHaveCount(1);
    await filter.fill('REPORT');
    await expect(entries).toHaveCount(1);
    await expect(entries.first()).toHaveText('Report.txt');
    await filter.press('ArrowDown');
    await expect(entries.first()).toBeFocused();
    await expect(entries.first()).toHaveAttribute('aria-pressed', 'true');
    await filter.press('Backspace');
    await expect(entries.first()).toHaveText('Report.txt');
    await expect(page.locator('.location')).toHaveValue('/home/test');
    await filter.fill('missing');
    await expect(page.getByText('No matching items')).toBeVisible();
    await filter.press('Escape');
    await expect(entries).toHaveCount(3);

    await entries.getByText('Documents').click();
    await expect(entries.first()).toHaveText('Notes.txt');
    await filter.fill('notes');
    await page.getByRole('button', { name: 'New tab' }).click();
    await expect(filter).toHaveText('');
    await page.getByRole('tab', { name: '/home/test/Documents' }).first().click();
    await expect(filter).toHaveText('notes');
    await page.keyboard.press('Control+l');
    await expect(page.locator('.location')).toBeFocused();
    await expect(page.locator('.location')).toHaveValue('/home/test/Documents');
    await page.keyboard.press('x');
    await expect(page.locator('.location')).toBeFocused();
    await expect(page.locator('.location')).toHaveValue('x');
    await expect(filter).toHaveText('notes');
});

test('hidden files can be toggled while filtering and switching tabs', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory' && args.path === '/home/test') return {
                entries: [
                    { name: 'Folder', path: '/hidden-only', isDirectory: true, isHidden: false },
                    { name: '.secret', path: '/home/test/.secret', isDirectory: false, isHidden: true }
                ], failures: []
            };
            if (command === 'list_directory' && args.path === '/hidden-only') return {
                entries: [{ name: '.private', path: '/hidden-only/.private', isDirectory: false, isHidden: true }], failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const entries = page.locator('.tauri-entry');
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await expect(entries).toHaveCount(2);
    await page.getByRole('button', { name: 'Hide Hidden Files' }).click();
    await expect(entries).toHaveCount(1);
    await filter.fill('secret');
    await expect(page.getByText('No matching items')).toBeVisible();
    await page.getByRole('button', { name: 'Show Hidden Files' }).click();
    await expect(entries).toHaveText('.secret');
    await filter.press('Escape');
    await entries.getByText('Folder').click();
    await page.getByRole('button', { name: 'Hide Hidden Files' }).click();
    await expect(page.getByText('This folder contains only hidden items')).toBeVisible();
    await page.getByRole('button', { name: 'New tab' }).click();
    await expect(page.getByText('This folder contains only hidden items')).toBeVisible();
    await page.getByRole('button', { name: 'Show Hidden Files' }).click();
    await expect(entries).toHaveText('.private');
});

test('selection follows visible entries and stays with its tab', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return {
                entries: ['Alpha', 'Beta', 'Gamma'].map(name => ({ name, path: `/home/test/${name}`, isDirectory: false })),
                failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const entries = page.locator('.tauri-entry');
    const selected = page.locator('.tauri-entry[aria-pressed="true"]');
    await expect(entries).toHaveCount(3);
    await expect(selected).toHaveCount(0);
    await page.getByRole('button', { name: 'Alpha', exact: true }).click({ position: { x: 2, y: 2 } });
    await entries.getByText('Gamma').click({ modifiers: ['Control'] });
    await expect(selected).toHaveCount(2);
    await entries.getByText('Alpha').click({ modifiers: ['Shift'] });
    await expect(selected).toHaveCount(3);
    await page.getByRole('button', { name: 'New tab' }).click();
    await expect(entries).toHaveCount(3);
    await expect(selected).toHaveCount(0);
    await page.getByRole('tab', { name: '/home/test' }).first().click();
    await expect(selected).toHaveCount(3);
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('beta');
    await expect(selected).toHaveText('Beta');
    await filter.press('Escape');
    await entries.filter({ hasText: 'Alpha' }).focus();
    await page.keyboard.press('Control+a');
    await expect(selected).toHaveCount(3);
    await page.keyboard.press('Escape');
    await expect(selected).toHaveCount(0);
    await page.keyboard.press('ArrowRight');
    await expect(selected).toHaveText('Beta');
    await expect(entries.filter({ hasText: 'Beta' })).toBeFocused();
    await page.keyboard.press('Shift+ArrowRight');
    await expect(selected).toHaveCount(2);
    await expect(entries.filter({ hasText: 'Gamma' })).toBeFocused();
    const folder = page.getByRole('region', { name: 'Folder contents' });
    const bounds = await folder.boundingBox();
    await folder.click({ position: { x: 24, y: bounds.height - 12 }, modifiers: ['Control'] });
    await expect(selected).toHaveCount(2);
    await folder.click({ position: { x: 24, y: bounds.height - 12 } });
    await expect(selected).toHaveCount(0);
});

for (const layout of ['grid', 'list', 'grouped']) {
    test(`drag selection preserves its results in ${layout} view`, async ({ page }) => {
        await page.emulateMedia({ colorScheme: 'light' });
        await statusFixture(page);
        if (layout === 'list') await page.getByRole('button', { name: 'List View', exact: true }).click();
        if (layout === 'grouped') await chooseToolbarViewOption(page, 'Group By', 'Type');

        const folder = page.getByRole('region', { name: 'Folder contents' });
        const alpha = folder.getByRole('button', { name: 'Alpha', exact: true });
        const beta = folder.getByRole('button', { name: 'Beta', exact: true });
        const rectangle = page.locator('.selection-rectangle');
        const bounds = await folder.boundingBox();
        const first = await alpha.boundingBox();
        const start = { x: bounds.x + 4, y: first.y + 3 };
        const end = { x: first.x + first.width - 5, y: first.y + first.height - 4 };
        const name = alpha.locator('.tauri-entry-name');
        const canSelectText = () => name.evaluate(el => el.dispatchEvent(
            new Event('selectstart', { bubbles: true, cancelable: true })
        ));
        const drag = async () => {
            await page.mouse.move(start.x, start.y);
            await page.mouse.down();
            await expect(name).toHaveCSS('user-select', 'none');
            expect(await canSelectText()).toBe(false);
            await page.mouse.move(end.x, end.y, { steps: 5 });
            await expect(rectangle).toBeVisible();
            await expect(rectangle).toHaveCSS('border-top-color', 'rgb(53, 132, 228)');
            await expect(rectangle).toHaveCSS('border-radius', '4px');
            await expect(alpha).toHaveAttribute('aria-pressed', 'true');
        };

        await beta.click();
        await drag();
        await expect(beta).toHaveAttribute('aria-pressed', 'false');
        await page.keyboard.press('Escape');
        await expect(rectangle).toBeHidden();
        await page.mouse.up();
        await expect(alpha).toHaveAttribute('aria-pressed', 'false');
        await expect(beta).toHaveAttribute('aria-pressed', 'true');

        await page.keyboard.down('Control');
        await drag();
        await page.mouse.up();
        await page.keyboard.up('Control');
        await expect(rectangle).toBeHidden();
        expect(await canSelectText()).toBe(true);
        await expect(alpha).toHaveAttribute('aria-pressed', 'true');
        await expect(beta).toHaveAttribute('aria-pressed', 'true');
        await folder.click({ position: { x: 4, y: bounds.height - 12 } });
        await expect(folder.locator('[aria-pressed="true"]')).toHaveCount(0);
    });
}

async function installFileDragFixture(page, name = 'Alpha') {
    await page.addInitScript(name => {
        const callbacks = new Map();
        const listeners = new Map();
        window.nativeDragEvents = listeners;
        window.fireNativeDrag = (event, payload) => {
            const handler = listeners.get(event);
            callbacks.get(handler)({ event, payload, id: handler });
        };
        window.dragTransferCalls = [];
        window.dragTransferChannels = [];
        window.outgoingDrags = [];
        window.droppedProperties = [];
        const root = '/home/test';
        const rootEntries = [
            { name, path: `${root}/Alpha` },
            { name: 'Beta', path: `${root}/Beta` },
            { name: 'Folder', path: `${root}/Folder`, isDirectory: true, isWritable: true },
            { name: 'Locked', path: `${root}/Locked`, isDirectory: true, isWritable: false }
        ];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return root;
            if (command === 'filesystem_root') return '/';
            if (command === 'copy_supported' || command === 'delete_supported') return true;
            if (command === 'list_devices' && window.dropSpace) {
                return [{ name: 'USB', path: '/place', kind: 'disk', mounted: true }];
            }
            if (command === 'device_disk_space' && window.dropSpace) {
                window.dropSpace.paths.push(args.path);
                if (args.path === '/place' && window.dropSpace.pending) {
                    return new Promise(resolve => { window.resolveSpace = resolve; });
                }
                const { available, home = 2048 } = window.dropSpace;
                return { total: 4096, available: args.path === '/place' ? available : home };
            }
            if (command === 'user_places') return [{ name: 'Drop place', path: '/place' }];
            if (command === 'list_directory') return { entries: args.path === root ? rootEntries : [], failures: [] };
            if (command === 'entry_properties') {
                window.droppedProperties.push(args.path);
                if (args.path === '/native/missing') throw new Error('File no longer exists');
                return { path: args.path, name: args.path.split('/').at(-1), isDirectory: args.path === '/native/folder' };
            }
            if (command === 'plugin:event|listen') {
                listeners.set(args.event, args.handler);
                return args.handler;
            }
            if (command === 'drag_files_out') {
                window.outgoingDrags.push(args.paths);
                return null;
            }
            if (command === 'start_copy') {
                const { progress, ...request } = args;
                window.dragTransferCalls.push(request);
                window.dragTransferChannels.push(progress);
                return String(window.dragTransferCalls.length);
            }
            return null;
        } } };
        window.__TAURI_INTERNALS__.transformCallback = callback => {
            const id = callbacks.size + 1;
            callbacks.set(id, callback);
            return id;
        };
    }, name);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(4);
}

async function dragFileTo(page, source, target) {
    const origin = await source.boundingBox();
    const destination = await target.boundingBox();
    await page.mouse.move(origin.x + origin.width / 2, origin.y + origin.height / 2);
    await page.mouse.down();
    await page.mouse.move(destination.x + destination.width / 2, destination.y + destination.height / 2, { steps: 8 });
    await expect(page.locator('.tauri-file-drag-ghost')).toBeVisible();
}

test('card tooltips stay hidden during Move and Copy and return on Escape', async ({ page }) => {
    await installFileDragFixture(page);
    const source = page.getByRole('button', { name: 'Alpha', exact: true });
    const folder = page.getByRole('button', { name: 'Folder', exact: true });
    await expect(folder).toHaveAttribute('title', '/home/test/Folder');
    await dragFileTo(page, source, folder);
    await expect(source).not.toHaveAttribute('title');
    await expect(folder).not.toHaveAttribute('title');
    await page.keyboard.down('Control');
    await expect(page.locator('.tauri-file-drag-ghost')).toHaveText('Copy Alpha');
    await expect(folder).not.toHaveAttribute('title');
    await page.keyboard.press('Escape');
    await page.mouse.up();
    await page.keyboard.up('Control');
    await expect(folder).toHaveAttribute('title', '/home/test/Folder');
    await expect(source).toHaveAttribute('title', '/home/test/Alpha');
});

test('dragging selected items to a folder moves them and keeps the overwrite destination', async ({ page }) => {
    await installFileDragFixture(page);
    const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
    const beta = page.getByRole('button', { name: 'Beta', exact: true });
    const folder = page.getByRole('button', { name: 'Folder', exact: true });
    await alpha.click();
    await beta.click({ modifiers: ['Control'] });
    await dragFileTo(page, alpha, folder);
    await expect(page.locator('.tauri-file-drag-ghost')).toHaveText('Move 2 items');
    await expect(folder).toHaveClass(/tauri-drop-target/);
    await expect(folder).not.toHaveAttribute('title');
    await page.mouse.up();
    await expect(folder).toHaveAttribute('title', '/home/test/Folder');
    await expect(page.locator('.tauri-file-drag-ghost')).toHaveCount(0);
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
    expect(await page.evaluate(() => window.dragTransferCalls)).toEqual([{
        sources: ['/home/test/Alpha', '/home/test/Beta'], destination: '/home/test/Folder', overwrites: [], moveSources: true
    }]);

    const conflict = { source: '/home/test/Alpha', destination: '/home/test/Folder/Alpha', expected: 'before' };
    await page.evaluate(conflict => window.dragTransferChannels[0].onmessage({
        phase: 'finished', result: {
            completed: ['/home/test/Folder/Beta'], movedSources: ['/home/test/Beta'],
            conflicts: [conflict], failures: [], recovery: [], cancelled: false
        }
    }), conflict);
    await expect(beta).toHaveCount(0);
    const dialog = page.getByRole('dialog', { name: 'Move conflicts' });
    await expect(dialog).toBeVisible();
    await dialog.getByRole('button', { name: 'Overwrite', exact: true }).first().click();
    expect(await page.evaluate(() => window.dragTransferCalls[1])).toEqual({
        sources: ['/home/test/Alpha'], destination: '/home/test/Folder', overwrites: [conflict], moveSources: true
    });
});

test('Rename resolves a file and folder collision without overwrite approval', async ({ page }) => {
    await installFileDragFixture(page);
    const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
    await alpha.click();
    await dragFileTo(page, alpha, page.getByRole('button', { name: 'Folder', exact: true }));
    await page.mouse.up();
    const conflict = { source: '/home/test/Alpha', destination: '/home/test/Folder/Alpha', expected: 'tree:before', incompatible: true };
    await page.evaluate(conflict => window.dragTransferChannels[0].onmessage({
        phase: 'finished', result: { completed: [], movedSources: [], conflicts: [conflict], failures: [], cancelled: false }
    }), conflict);
    const dialog = page.getByRole('dialog');
    await expect(dialog.getByRole('button', { name: 'Overwrite' })).toHaveCount(0);
    await dialog.getByRole('button', { name: 'Rename' }).click();
    const input = dialog.getByRole('textbox', { name: 'New destination name' });
    await input.fill('../escape');
    await input.press('Enter');
    await expect(dialog).toBeVisible();
    await input.fill('New Alpha');
    await input.press('Enter');
    await expect(dialog).toBeHidden();
    expect(await page.evaluate(() => window.dragTransferCalls[1].overwrites)).toEqual([{ ...conflict, rename: 'New Alpha' }]);
});

test('move conflict choices keep deferred files in the same transfer', async ({ page }) => {
    await installFileDragFixture(page);
    const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
    const beta = page.getByRole('button', { name: 'Beta', exact: true });
    await alpha.click();
    await beta.click({ modifiers: ['Control'] });
    await dragFileTo(page, alpha, page.getByRole('button', { name: 'Folder', exact: true }));
    await page.mouse.up();
    const conflict = { source: '/home/test/Alpha', destination: '/home/test/Folder/Alpha', expected: 'before' };
    await page.evaluate(conflict => window.dragTransferChannels[0].onmessage({
        phase: 'finished', result: {
            completed: [], movedSources: [], deferredSources: ['/home/test/Beta'],
            conflicts: [conflict], failures: [], recovery: [], cancelled: false
        }
    }), conflict);
    await expect(beta).toHaveCount(1);
    await page.getByRole('dialog').getByRole('button', { name: 'Overwrite', exact: true }).first().click();
    expect(await page.evaluate(() => window.dragTransferCalls[1])).toEqual({
        sources: ['/home/test/Beta', '/home/test/Alpha'], destination: '/home/test/Folder',
        overwrites: [conflict], moveSources: true
    });
});

test('Merge All keeps file overwrite approval separate', async ({ page }) => {
    await installFileDragFixture(page);
    const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
    await alpha.click();
    await page.getByRole('button', { name: 'Beta', exact: true }).click({ modifiers: ['Control'] });
    await dragFileTo(page, alpha, page.getByRole('button', { name: 'Folder', exact: true }));
    await page.mouse.up();
    const conflicts = ['Alpha', 'Beta'].map(name => {
        const source = '/home/test/' + name;
        const destination = '/home/test/Folder/' + name;
        return { source, destination, expected: 'tree:before', merge: [
            { source: source + '/Note', destination: destination + '/Note', expected: 'before', replace: false, incompatible: false }
        ] };
    });
    await page.evaluate(conflicts => window.dragTransferChannels[0].onmessage({
        phase: 'finished', result: { completed: [], movedSources: [], conflicts, failures: [], recovery: [], cancelled: false }
    }), conflicts);
    const dialog = page.getByRole('dialog');
    await dialog.getByRole('button', { name: 'Merge All' }).click();
    await expect(dialog).toHaveAccessibleName('Files with the same name');
    expect(await page.evaluate(() => window.dragTransferCalls.length)).toBe(1);
    await dialog.getByRole('button', { name: 'Overwrite', exact: true }).first().click();
    await dialog.getByRole('button', { name: 'Keep', exact: true }).click();
    conflicts[0].merge[0].replace = true;
    expect(await page.evaluate(() => window.dragTransferCalls[1].overwrites)).toEqual(conflicts);
});

for (const pending of [false, true]) {
    test(`drop refreshes target disk space with a ${pending ? 'pending' : 'cached'} reading`, async ({ page }) => {
        await page.addInitScript(pending => {
            window.dropSpace = { paths: [], available: 2048, pending };
        }, pending);
        await installFileDragFixture(page);
        const usb = page.getByRole('button', { name: 'USB', exact: true });
        await expect(usb).toHaveAccessibleDescription(pending ? 'Checking disk space…' : '2.0 kB free of 4.0 kB');
        const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
        await dragFileTo(page, alpha, usb);
        await page.keyboard.down('Control');
        await page.mouse.up();
        await page.keyboard.up('Control');
        await expect.poll(() => page.evaluate(() => window.dragTransferCalls[0]?.destination)).toBe('/place');
        await page.evaluate(() => {
            window.dropSpace.available = 1024;
            window.dropSpace.pending = false;
            window.dragTransferChannels[0].onmessage({
                phase: 'finished', entries: [{ name: 'Alpha', path: '/place/Alpha' }],
                result: { completed: ['/place/Alpha'], movedSources: [], failures: [], conflicts: [], cancelled: false }
            });
            window.resolveSpace?.({ total: 4096, available: 2048 });
        });
        await expect(usb).toHaveAccessibleDescription('1.0 kB free of 4.0 kB');
        await expect(usb.locator('progress')).toHaveJSProperty('value', 75);
        const space = page.getByRole('status', { name: 'Current location disk space' });
        await expect(space).toContainText('Available: 2.0 kB');
        await usb.click();
        await expect(space).toContainText('Available: 1.0 kB');
        expect(await page.evaluate(() => window.dropSpace.paths.filter(path => path === '/place'))).toHaveLength(2);
    });
}

test('drop refreshes both disks after moving and neither after cancelling without changes', async ({ page }) => {
    await page.addInitScript(() => { window.dropSpace = { paths: [], available: 2048 }; });
    await installFileDragFixture(page);
    const usb = page.getByRole('button', { name: 'USB', exact: true });
    const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
    const space = page.getByRole('status', { name: 'Current location disk space' });
    await expect(usb).toHaveAccessibleDescription('2.0 kB free of 4.0 kB');
    await expect(space).toContainText('Available: 2.0 kB');
    for (const cancelled of [true, false]) {
        await dragFileTo(page, alpha, usb);
        await page.mouse.up();
        await expect.poll(() => page.evaluate(() => window.dragTransferChannels.length)).toBe(cancelled ? 1 : 2);
        await page.evaluate(cancelled => {
            Object.assign(window.dropSpace, { paths: [], available: 1024, home: 3072 });
            window.dragTransferChannels.at(-1).onmessage({
                phase: 'finished',
                result: {
                    completed: cancelled ? [] : ['/place/Alpha'],
                    movedSources: cancelled ? [] : ['/home/test/Alpha'],
                    failures: [], conflicts: [], cancelled
                }
            });
        }, cancelled);
        if (cancelled) expect(await page.evaluate(() => window.dropSpace.paths)).toEqual([]);
    }
    await expect(usb).toHaveAccessibleDescription('1.0 kB free of 4.0 kB');
    await expect(space).toContainText('Available: 3.0 kB');
});

test('internal drag switches mode live and accepts sidebar and tab targets', async ({ page }) => {
    await installFileDragFixture(page);
    const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
    const beta = page.getByRole('button', { name: 'Beta', exact: true });
    const sidebarTarget = page.getByRole('button', { name: 'Drop place', exact: true });
    const locked = page.getByRole('button', { name: 'Locked, read only', exact: true });
    const ghost = page.locator('.tauri-file-drag-ghost');

    await beta.click();
    await page.keyboard.press('Control+c');
    await dragFileTo(page, alpha, locked);
    await expect(ghost).toHaveClass(/tauri-drop-denied/);
    await page.mouse.up();
    expect(await page.evaluate(() => window.dragTransferCalls)).toEqual([]);

    await dragFileTo(page, alpha, sidebarTarget);
    await expect(ghost).toHaveText('Move Alpha');
    await expect(ghost.locator('.tauri-entry-icon')).toBeVisible();
    expect(await ghost.evaluate(el => getComputedStyle(el, '::after').content)).toBe('none');
    await page.keyboard.down('Control');
    await expect(ghost).toHaveText('Copy Alpha');
    expect(await ghost.evaluate(el => getComputedStyle(el, '::after').content)).toBe('"+"');
    await expect(sidebarTarget).toHaveClass(/tauri-drop-target/);
    await page.mouse.up();
    await page.keyboard.up('Control');
    expect(await page.evaluate(() => window.dragTransferCalls[0])).toEqual({
        sources: ['/home/test/Alpha'], destination: '/place', overwrites: [], moveSources: false
    });

    await page.keyboard.press('Control+v');
    expect(await page.evaluate(() => window.dragTransferCalls[1]?.sources)).toEqual(['/home/test/Beta']);
    await page.keyboard.press('Control+t');
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill('/tab-dest');
    await location.press('Enter');
    await expect(page.getByRole('heading', { name: 'This folder is empty' })).toBeVisible();
    await page.getByRole('tab', { name: '/home/test', exact: true }).click();
    const tab = page.getByRole('tab', { name: '/tab-dest', exact: true });
    const folder = page.getByRole('button', { name: 'Folder', exact: true });
    await dragFileTo(page, folder, tab);
    await expect(ghost.locator('img.tauri-entry-icon')).toHaveAttribute('src', /folder\.svg$/);
    await expect(tab).toHaveClass(/tauri-drop-target/);
    await page.keyboard.press('Escape');
    await page.mouse.up();
    await expect(tab).not.toHaveClass(/tauri-drop-target/);
    await expect(folder).toHaveAttribute('aria-pressed', 'true');
    await page.keyboard.press('Escape');
    await expect(folder).toHaveAttribute('aria-pressed', 'false');
    await expect(folder).not.toBeFocused();
    await expect(folder).toHaveCSS('outline-style', 'none');
    expect(await page.evaluate(() => window.dragTransferCalls)).toHaveLength(2);
    await dragFileTo(page, alpha, tab);
    await page.mouse.up();
    const move = page.getByRole('group', { name: 'Move to /tab-dest' });
    await expect(move).toContainText('Waiting for another operation…');
    expect(await page.evaluate(() => window.dragTransferCalls)).toHaveLength(2);
    await page.evaluate(event => window.dragTransferChannels[0].onmessage(event), successfulTransfer);
    await expect.poll(() => page.evaluate(() => window.dragTransferCalls[2])).toEqual({
        sources: ['/home/test/Alpha'], destination: '/tab-dest', overwrites: [], moveSources: true
    });
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
});

for (const [length, name] of [
    ['short', 'testing'],
    ['long', 'An especially long filename that cannot fit in the drag preview.pdf']
]) {
    test(`the Copy indicator fits beside a ${length} drag label at the window edge`, async ({ page }) => {
        await installFileDragFixture(page, name);
        const source = await page.getByRole('button', { name, exact: true }).boundingBox();
        const { width, height } = page.viewportSize();
        await page.mouse.move(source.x + source.width / 2, source.y + source.height / 2);
        await page.mouse.down();
        await page.keyboard.down('Control');
        await page.mouse.move(width - 3, height - 60, { steps: 8 });
        const ghost = page.locator('.tauri-file-drag-ghost');
        await expect(ghost.locator('.tauri-file-drag-mode')).toHaveText('Copy');
        await expect(ghost.locator('.tauri-file-drag-name')).toHaveText(name);
        expect((await ghost.boundingBox()).width).toBeCloseTo(source.width, 0);
        expect(await ghost.evaluate(el => {
            const box = el.getBoundingClientRect();
            const name = el.querySelector('.tauri-file-drag-name');
            return {
                withinWindow: box.right <= innerWidth,
                clippedName: name.scrollWidth > name.clientWidth,
                badge: getComputedStyle(el, '::after').content
            };
        })).toEqual({ withinWindow: true, clippedName: length === 'long', badge: '"+"' });
        await page.keyboard.press('Escape');
        await page.mouse.up();
        await page.keyboard.up('Control');
    });
}

test('list files and folders use the same drag preview as grid cards', async ({ page }) => {
    await installFileDragFixture(page);
    const place = page.getByRole('button', { name: 'Drop place', exact: true });
    const ghost = page.locator('.tauri-file-drag-ghost');
    for (const [width, name] of [[1280, 'Alpha'], [800, 'Folder']]) {
        await page.setViewportSize({ width, height: 720 });
        const entry = page.getByRole('button', { name, exact: true });
        await dragFileTo(page, entry, place);
        const grid = await ghost.boundingBox();
        await page.keyboard.press('Escape');
        await page.mouse.up();

        await page.getByRole('button', { name: 'List View', exact: true }).click();
        expect((await entry.boundingBox()).width).toBeGreaterThan(grid.width);
        await dragFileTo(page, entry, place);
        await expect(ghost.locator('.tauri-file-drag-name')).toHaveText(name);
        await expect(ghost.locator('.tauri-file-drag-mode')).toHaveText('Move');
        await expect(ghost.locator('.tauri-entry-icon')).toBeVisible();
        const list = await ghost.boundingBox();
        expect(list.width).toBeCloseTo(grid.width, 0);
        expect(list.height).toBe(grid.height);
        await expect(place).toHaveClass(/tauri-drop-target/);
        await page.keyboard.press('Escape');
        await page.mouse.up();
        await page.getByRole('button', { name: 'Grid View', exact: true }).click();
    }
});

for (const [platform, scale] of [['Linux x86_64', 1], ['Win32', 2]]) {
    test(`native file drops copy files and resolve coordinates on ${platform}`, async ({ page }) => {
        await page.addInitScript(platform => {
            Object.defineProperty(navigator, 'platform', { value: platform });
            Object.defineProperty(window, 'devicePixelRatio', { value: 2 });
        }, platform);
        await installFileDragFixture(page);
        await expect.poll(() => page.evaluate(() => window.nativeDragEvents.has('tauri://drag-leave'))).toBe(true);
        const folder = page.getByRole('button', { name: 'Folder', exact: true });
        const sidebar = page.getByRole('button', { name: 'Drop place', exact: true });
        const events = async (event, target, paths) => {
            const bounds = await target.boundingBox();
            const position = { x: (bounds.x + bounds.width / 2) * scale, y: (bounds.y + bounds.height / 2) * scale };
            await page.evaluate(({ event, payload }) => window.fireNativeDrag(event, payload), {
                event: `tauri://drag-${event}`, payload: { position, paths }
            });
        };
        const paths = ['/native/report.pdf', '/native/report.pdf', 'https://invalid.example/item'];
        await events('enter', folder, paths);
        await expect(folder).not.toHaveAttribute('title');
        await expect(folder).toHaveClass(/tauri-drop-target/);
        await events('over', sidebar);
        await expect(folder).not.toHaveClass(/tauri-drop-target/);
        await expect(sidebar).toHaveClass(/tauri-drop-target/);
        await page.evaluate(() => window.fireNativeDrag('tauri://drag-leave'));
        await expect(sidebar).not.toHaveClass(/tauri-drop-target/);
        await expect(folder).toHaveAttribute('title', '/home/test/Folder');
        expect(await page.evaluate(() => window.dragTransferCalls)).toEqual([]);

        await events('drop', folder, paths);
        await expect.poll(() => page.evaluate(() => window.dragTransferCalls)).toEqual([{
            sources: ['/native/report.pdf'], destination: '/home/test/Folder', overwrites: [], moveSources: false
        }]);
        await expect(folder).not.toHaveClass(/tauri-drop-target/);
        await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
        await folder.locator('.tauri-entry-name').click();
        const empty = page.getByRole('heading', { name: 'This folder is empty' });
        await expect(empty).toBeVisible();
        await events('drop', empty, ['/native/notes.txt']);
        await expect(page.getByRole('group', { name: 'Copy to /home/test/Folder' }).filter({ hasText: 'Waiting for another operation…' })).toBeVisible();
        await page.evaluate(result => window.dragTransferChannels[0].onmessage(result), successfulTransfer);
        await expect.poll(() => page.evaluate(() => window.dragTransferCalls[1]?.destination)).toBe('/home/test/Folder');
    });
}

for (const platform of ['Linux x86_64', 'Win32']) {
    test(`dragging outside the window hands selected files to the native drag command on ${platform}`, async ({ page }) => {
        await page.addInitScript(platform => Object.defineProperty(navigator, 'platform', { value: platform }), platform);
        await installFileDragFixture(page);
        const alpha = page.getByRole('button', { name: 'Alpha', exact: true });
        const beta = page.getByRole('button', { name: 'Beta', exact: true });
        await alpha.click({ modifiers: ['Shift'] });
        await beta.click({ modifiers: ['Control'] });
        const box = await alpha.boundingBox();
        await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
        await page.mouse.down();
        await page.mouse.move(box.x + box.width / 2 + 20, box.y + box.height / 2);
        await expect(page.locator('.tauri-file-drag-ghost')).toBeVisible();
        expect(await page.evaluate(() => window.outgoingDrags)).toEqual([]);
        await page.mouse.move(page.viewportSize().width + 5, box.y + box.height / 2);
        await expect.poll(() => page.evaluate(() => window.outgoingDrags)).toEqual([
            ['/home/test/Alpha', '/home/test/Beta']
        ]);
        await page.mouse.up();
        await expect(page.locator('.tauri-file-drag-ghost')).toHaveCount(0);
        expect(await page.evaluate(() => window.dragTransferCalls)).toEqual([]);
    });
}

test('native Workspace drops create shortcuts using real entry types without copying', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' }));
    await installFileDragFixture(page);
    await expect.poll(() => page.evaluate(() => window.nativeDragEvents.has('tauri://drag-drop'))).toBe(true);
    const workspace = page.locator('.tauri-workspace-shortcuts');
    const selected = page.getByRole('button', { name: 'Alpha', exact: true });
    await selected.click({ modifiers: ['Shift'] });
    const { x, y, width, height } = await workspace.getByRole('button', { name: 'Workspace', exact: true }).boundingBox();
    const position = { x: x + width / 2, y: y + height / 2 };
    const paths = ['/native/report.pdf', '/native/folder', '/native/missing', '/native/report.pdf'];
    await page.evaluate(payload => window.fireNativeDrag('tauri://drag-enter', payload), { position, paths });
    await expect(workspace).toHaveClass(/tauri-drop-target/);
    await page.evaluate(payload => window.fireNativeDrag('tauri://drag-drop', payload), { position, paths });
    await expect(workspace).not.toHaveClass(/tauri-drop-target/);
    await expect(workspace.locator('.tauri-workspace-place')).toHaveText(['folder', 'report.pdf']);
    await expect(selected).toHaveAttribute('aria-pressed', 'true');
    await expect(page.getByText('Could not add 1 dropped item to Workspace.')).toBeVisible();
    expect(await page.evaluate(() => window.droppedProperties)).toEqual(paths.slice(0, 3));
    expect(await page.evaluate(() => window.dragTransferCalls)).toEqual([]);
    const shortcuts = await page.evaluate(() => JSON.parse(localStorage.getItem('sfm.workspace.v1')));
    expect(shortcuts).toEqual([
        { path: '/native/folder', name: 'folder', isDirectory: true },
        { path: '/native/report.pdf', name: 'report.pdf', isDirectory: false }
    ]);
});

async function directoryWatchFixture(page, provider = '/home/test') {
    await page.addInitScript(provider => {
        const callbacks = new Map();
        let watcher;
        window.watchRequests = [];
        window.watchedListingCalls = [];
        window.watchedNames = ['Alpha', 'Beta', 'Keep'];
        localStorage.setItem('sfm.view.sort', 'name:asc');
        window.notifyDirectory = (path, renames = []) => callbacks.get(watcher)({
            event: 'directory-changed', payload: { path, renames }, id: watcher
        });
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'plugin:event|listen' && args.event === 'directory-changed') {
                watcher = args.handler;
                return watcher;
            }
            if (command === 'resolve_mounted_location') return args.address;
            if (command === 'watch_directories') window.watchRequests.push(args.paths);
            if (command === 'list_directory') {
                window.watchedListingCalls.push(args.path);
                const names = args.path === provider ? window.watchedNames : args.path === '/home/test' ? ['Alpha', 'Beta', 'Keep'] : ['Elsewhere'];
                const listing = { entries: names.map(name => ({ name, path: `${args.path}/${name}` })), failures: [] };
                if (window.partial) listing.failures.push({ path: args.path, message: 'Interrupted enumeration' });
                if (args.path === provider && window.delayWatch) {
                    return new Promise(resolve => { window.releaseWatch = () => resolve(listing); });
                }
                return listing;
            }
            return null;
        } } };
        window.__TAURI_INTERNALS__.transformCallback = callback => {
            const id = callbacks.size + 1;
            callbacks.set(id, callback);
            return id;
        };
    }, provider);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(3);
    await expect.poll(() => page.evaluate(() => window.watchRequests.at(-1))).toEqual(['/home/test']);
}

for (const [provider, paired] of [['dav://server/docs', true], ['smb://server/share', false]]) {
    test(`provider watches share updates across tabs for ${provider}`, async ({ page }) => {
        await directoryWatchFixture(page, provider);
        await page.keyboard.press('Control+t');
        await page.keyboard.press('Control+l');
        const location = page.getByRole('combobox', { name: 'Location', exact: true });
        await location.fill(provider);
        await location.press('Enter');
        const names = page.locator('.tauri-entry-name');
        await expect(names).toHaveText(['Alpha', 'Beta', 'Keep']);
        await expect.poll(() => page.evaluate(() => window.watchRequests.at(-1))).toEqual(['/home/test', provider]);
        const card = name => page.getByRole('button', { name, exact: true });
        await card('Keep').click();
        await page.keyboard.press('Control+t');
        await expect(page.getByRole('tab')).toHaveCount(3);
        await card('Alpha').click();

        const refresh = async (entries, { partial = false, rename = false, repeat = false } = {}) => {
            const reads = await page.evaluate(({ provider, entries, paired, partial, rename, repeat }) => {
                const before = window.watchedListingCalls.length;
                window.watchedNames = entries;
                window.partial = partial;
                const pairs = rename && paired ? [[provider + '/Alpha', provider + '/Gamma']] : [];
                window.notifyDirectory(provider, pairs);
                if (repeat) {
                    window.notifyDirectory(provider, pairs);
                    window.notifyDirectory(provider, pairs);
                }
                return before;
            }, { provider, entries, paired, partial, rename, repeat });
            expect(await page.evaluate(start => window.watchedListingCalls.slice(start), reads))
                .toEqual(repeat ? [provider, provider] : [provider]);
        };

        await refresh(['Alpha', 'Beta', 'Keep', 'New'], { repeat: true });
        await expect(names).toHaveText(['Alpha', 'Beta', 'Keep', 'New']);
        await refresh(['Beta', 'Gamma', 'Keep', 'New'], { rename: true });
        await expect(names).toHaveText(['Beta', 'Gamma', 'Keep', 'New']);
        await expect(card('Gamma')).toHaveAttribute('aria-pressed', String(paired));
        if (paired) await expect(card('Gamma')).toBeFocused();
        await refresh(['Gamma'], { partial: true });
        await expect(names).toHaveText(['Beta', 'Gamma', 'Keep', 'New']);
        await refresh(['Gamma', 'Keep', 'New'], { repeat: true });
        await expect(names).toHaveText(['Gamma', 'Keep', 'New']);
        await page.keyboard.press('Control+Shift+Tab');
        await expect(names).toHaveText(['Gamma', 'Keep', 'New']);
        await expect(card('Keep')).toHaveAttribute('aria-pressed', 'true');
        await expect(card('Gamma')).toHaveAttribute('aria-pressed', 'false');
        await page.keyboard.press('Control+Shift+Tab');
        await expect(names).toHaveText(['Alpha', 'Beta', 'Keep']);
    });
}

test('directory watches share a snapshot, preserve cards, and ignore a stale listing after navigation', async ({ page }) => {
    await directoryWatchFixture(page);
    await page.keyboard.press('Control+t');
    await expect(page.getByRole('tab')).toHaveCount(2);
    await expect(page.locator('.tauri-entry')).toHaveCount(3);
    expect(await page.evaluate(() => window.watchRequests)).toEqual([['/home/test']]);
    await page.getByRole('button', { name: 'Alpha', exact: true }).click();
    const keep = page.getByRole('button', { name: 'Keep', exact: true });
    const originalCard = await keep.elementHandle();

    await page.evaluate(() => {
        window.watchedNames = ['Gamma', 'Keep', 'New'];
        window.notifyDirectory('/home/test', [['/home/test/Alpha', '/home/test/Gamma']]);
    });
    const gamma = page.getByRole('button', { name: 'Gamma', exact: true });
    await expect(gamma).toBeFocused();
    await expect(gamma).toHaveAttribute('aria-pressed', 'true');
    await expect(page.getByRole('button', { name: 'Beta', exact: true })).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'New', exact: true })).toBeVisible();
    expect(await keep.evaluate((card, original) => card === original, originalCard)).toBe(true);
    expect(await page.evaluate(() => window.watchedListingCalls)).toEqual(Array(3).fill('/home/test'));
    await page.keyboard.press('Control+Shift+Tab');
    await expect(gamma).toBeVisible();
    expect(await page.evaluate(() => window.watchedListingCalls)).toEqual(Array(3).fill('/home/test'));

    await page.evaluate(() => {
        window.delayWatch = true;
        window.watchedNames = ['Stale'];
        window.notifyDirectory('/home/test');
    });
    await expect.poll(() => page.evaluate(() => typeof window.releaseWatch)).toBe('function');
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill('/elsewhere');
    await location.press('Enter');
    await expect(page.locator('.tauri-entry-name')).toHaveText('Elsewhere');
    await page.getByRole('button', { name: 'Close /home/test tab' }).click();
    await expect.poll(() => page.evaluate(() => window.watchRequests.at(-1))).toEqual(['/elsewhere']);
    await page.evaluate(() => window.releaseWatch());
    await expect(page.locator('.tauri-entry-name')).toHaveText('Elsewhere');
    await expect(page.getByRole('button', { name: 'Stale', exact: true })).toHaveCount(0);
});

test('history shortcuts and delayed up requests stay with their tab', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'parent_directory') return new Promise(resolve => { window.finishParent = resolve; });
            if (command === 'list_directory') return {
                entries: args.path === '/home/test'
                    ? [{ name: 'Folder', path: '/home/test/Folder', isDirectory: true }]
                    : [{ name: 'Inside', path: `${args.path}/Inside`, isDirectory: false }],
                failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const entries = page.locator('.tauri-entry-name');
    const back = page.getByRole('button', { name: 'Back', exact: true });
    const forward = page.getByRole('button', { name: 'Forward', exact: true });
    const up = page.getByRole('button', { name: 'Up One Level', exact: true });
    await expect(entries).toHaveText('Folder');
    await expect(back).toBeDisabled();
    await expect(forward).toBeDisabled();
    await expect(up).toBeEnabled();
    await entries.click();
    await expect(entries).toHaveText('Inside');
    await expect(back).toBeEnabled();
    await page.keyboard.press('Backspace');
    await expect(entries).toHaveText('Folder');
    await expect(forward).toBeEnabled();
    await page.keyboard.press('Alt+ArrowRight');
    await expect(entries).toHaveText('Inside');
    await page.keyboard.press('Alt+ArrowUp');
    await expect.poll(() => page.evaluate(() => typeof window.finishParent)).toBe('function');
    await page.getByRole('button', { name: 'New tab' }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveText('Folder');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test/Folder');
    await page.evaluate(() => window.finishParent('/home/test'));
    await expect(page.getByRole('tab', { selected: true })).toHaveText('Folder');
    await expect(entries).toHaveText('Inside');
    await up.click();
    await page.evaluate(() => window.finishParent('/home/test'));
    await expect(entries).toHaveText('Folder');
    await page.getByRole('button', { name: 'File System', exact: true }).click();
    await expect(up).toBeDisabled();
});

test('list and grid views retain filtering and selection', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return {
                entries: [
                    { name: 'Folder', path: '/home/test/Folder', isDirectory: true, mtime: 1700000000 },
                    { name: 'Report.txt', path: '/home/test/Report.txt', isDirectory: false, size: 2048, mtime: 1700000000 }
                ], failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const entries = page.locator('.tauri-entry');
    await expect(entries).toHaveCount(2);
    await page.getByRole('button', { name: 'Report.txt', exact: true }).click({ position: { x: 2, y: 2 } });
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(page.locator('.tauri-directory')).toHaveClass(/list_view/);
    await expect(page.locator('.tauri-list-header')).toContainText('Modified');
    await expect(entries.filter({ hasText: 'Report.txt' })).toContainText('2.0 kB');
    await expect(entries.filter({ hasText: 'Report.txt' })).toHaveAttribute('aria-pressed', 'true');
    await page.getByRole('textbox', { name: 'Filter files' }).fill('report');
    await expect(entries).toHaveCount(1);
    await page.getByRole('button', { name: 'Grid View' }).click();
    await expect(page.locator('.tauri-directory')).toHaveClass(/grid_view/);
    await expect(entries.locator('.tauri-entry-name')).toHaveText('Report.txt');
    await expect(entries).toHaveAttribute('aria-pressed', 'true');
});

test('navigation controls and list columns fit supported window sizes', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return {
                entries: [{ name: 'Report.txt', path: '/home/test/Report.txt', isDirectory: false, size: 2048, mtime: 1700000000 }],
                failures: []
            };
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(1);
    await page.getByRole('button', { name: 'List View' }).click();
    for (const viewport of [{ width: 1200, height: 800 }, { width: 760, height: 520 }]) {
        await page.setViewportSize(viewport);
        const bounds = await page.evaluate(() => {
            const selectors = ['.filter', '.find_menu', '.tab-header', '.tab-content-toolbar', '.tauri-entry'];
            return selectors.map(selector => {
                const rect = document.querySelector(selector).getBoundingClientRect();
                return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom, width: rect.width };
            });
        });
        for (const rect of bounds) {
            expect(rect.width).toBeGreaterThan(0);
            expect(rect.left).toBeGreaterThanOrEqual(0);
            expect(rect.right).toBeLessThanOrEqual(viewport.width);
            expect(rect.bottom).toBeLessThanOrEqual(viewport.height);
        }
        expect(bounds[0].right).toBeLessThanOrEqual(bounds[1].left + 1);
        expect(bounds[2].bottom).toBeLessThanOrEqual(bounds[3].top + 1);
        expect(bounds[3].bottom).toBeLessThanOrEqual(bounds[4].top + 1);
    }
});

test('Navbar disk space tracks the active mount and fits the minimum window width', async ({ page }) => {
    await page.setViewportSize({ width: 760, height: 520 });
    await page.addInitScript(() => {
        window.diskPaths = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_devices') return [{ name: 'USB', path: '/media/usb', mounted: true }];
            if (command === 'device_disk_space') {
                window.diskPaths.push(args.path);
                return { total: 4096, available: args.path === '/media/usb' ? 1024 : 2048 };
            }
            if (command === 'list_directory' || command === 'list_dashboard') return { entries: [], failures: [] };
            return [];
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const stats = page.getByRole('status', { name: 'Current location disk space' });
    await expect(stats.locator('span')).toHaveText(['Disk Space: 4.0 kB', 'Used Space: 2.0 kB', 'Available: 2.0 kB']);
    await page.getByRole('button', { name: 'USB', exact: true }).click();
    await expect(stats.locator('span')).toHaveText(['Disk Space: 4.0 kB', 'Used Space: 3.0 kB', 'Available: 1.0 kB']);
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill('/media/usb/folder');
    await location.press('Enter');
    await expect(stats.locator('span')).toHaveText(['Disk Space: 4.0 kB', 'Used Space: 3.0 kB', 'Available: 1.0 kB']);
    expect(await page.evaluate(() => window.diskPaths.filter(path => path === '/media/usb'))).toEqual(['/media/usb']);
    await page.keyboard.press('Control+l');
    await expect(location).toBeVisible();
    const bounds = await stats.boundingBox();
    const find = await page.getByRole('button', { name: 'Find Files' }).boundingBox();
    expect(bounds.x).toBeGreaterThanOrEqual(find.x + find.width - 1);
    expect(bounds.x + bounds.width).toBeLessThanOrEqual(760);
    const field = await location.boundingBox();
    expect(field.width).toBeGreaterThan(0);
    expect(field.x + field.width).toBeLessThan(find.x);
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Dashboard', exact: true }).click();
    await expect(stats).toBeHidden();
});

test('sidebar minibar keeps its icons navigable and restores the full sidebar', async ({ page }) => {
    await keyboardFixture(page);
    const sidebar = page.locator('#tauri-sidebar');
    const handle = page.getByRole('separator', { name: 'Resize sidebar' });
    const firstRow = sidebar.locator(':scope > :first-child');
    const root = sidebar.getByRole('button', { name: 'File System', exact: true });
    const label = root.locator('.tauri-place-label');
    const remote = sidebar.getByRole('button', { name: 'Remote', exact: true });
    const homeIcon = firstRow.locator('.bi-house-door');
    const rootIcon = root.locator('.bi-hdd');
    const iconLeft = icon => icon.evaluate(element => element.getBoundingClientRect().left);

    await expect(firstRow).toHaveAccessibleName('Home');
    await expect(sidebar).toHaveCSS('margin', '0px 0px 2px 2px');
    await expect(page.locator('.main')).toHaveCSS('margin', '0px 2px 2px');
    await expect(sidebar).toHaveCSS('border-radius', '10px');
    await expect(label).toBeVisible();
    const homeIconLeft = await iconLeft(homeIcon);
    const rootIconLeft = await iconLeft(rootIcon);
    const remoteIconLeft = await iconLeft(remote.locator('.bi-chevron-down'));
    await handle.focus();
    await page.keyboard.press('Control+b');
    await expect(firstRow).toHaveAccessibleName('Home');
    await expect(sidebar).toHaveCSS('border-radius', '10px');
    await expect(firstRow).toBeFocused();
    await expect(sidebar).toHaveCSS('width', '56px');
    await expect(handle).toBeHidden();
    await expect(label).toBeHidden();
    await expect(rootIcon).toBeVisible();
    expect(await iconLeft(homeIcon)).toBe(homeIconLeft);
    expect(await iconLeft(rootIcon)).toBe(rootIconLeft);
    expect(await iconLeft(remote.locator('.tauri-minibar-icon'))).toBe(remoteIconLeft);

    await remote.click();
    await expect(remote).toHaveAttribute('aria-expanded', 'false');
    await root.press('Enter');
    await expect(root).toHaveAttribute('aria-current', 'page');
    await expect.poll(() => page.evaluate(() => window.listCalls.includes('/'))).toBe(true);

    await page.keyboard.press('Control+b');
    await expect(sidebar).toHaveCSS('width', '220px');
    await expect(handle).toBeVisible();
    await expect(label).toBeVisible();
    await expect(remote).toHaveAttribute('aria-expanded', 'false');

    const view = page.locator('.titlebar-menu > .menu-item').filter({ hasText: /^View/ });
    await view.click();
    const item = page.getByRole('menuitemcheckbox', { name: /Sidebar/ });
    await expect(item).toHaveAttribute('aria-checked', 'true');
    await item.click();
    await expect(sidebar).toHaveCSS('width', '56px');
    await page.reload();
    await expect(sidebar).toHaveCSS('width', '56px');
    await expect(handle).toBeHidden();
    await view.click();
    await expect(item).toHaveAttribute('aria-checked', 'false');
    await item.press('Enter');
    await expect(sidebar).toHaveCSS('width', '220px');
    await page.reload();
    await expect(sidebar).toHaveCSS('width', '220px');
    await expect(handle).toBeVisible();
});

test('sidebar dragging saves its width and clamps it when the window narrows', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await keyboardFixture(page);
    const sidebar = page.locator('.sidebar');
    const handle = page.getByRole('separator', { name: 'Resize sidebar' });
    const message = page.locator('.footer .msg');
    await expect(sidebar).toHaveCSS('width', '220px');
    await expect(handle).toHaveCSS('width', '2px');
    await expect(message).toHaveCSS('user-select', 'text');
    const divider = await handle.boundingBox();
    const x = divider.x + divider.width / 2;
    const y = divider.y + divider.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await expect(message).toHaveCSS('user-select', 'none');
    await page.mouse.move(x + 90, y, { steps: 6 });
    await page.mouse.up();
    await expect(message).toHaveCSS('user-select', 'text');
    await expect(sidebar).toHaveCSS('width', '310px');
    await page.reload();
    await expect(sidebar).toHaveCSS('width', '310px');
    await page.keyboard.press('Control+b');
    await expect(handle).toBeHidden();
    await page.reload();
    await expect(sidebar).toHaveCSS('width', '56px');
    await page.keyboard.press('Control+b');
    await expect(sidebar).toHaveCSS('width', '310px');
    await handle.press('End');
    await expect(sidebar).toHaveCSS('width', '400px');
    await page.setViewportSize({ width: 760, height: 520 });
    await expect(sidebar).toHaveCSS('width', '396px');
    await expect(page.locator('.tauri-workspace')).toHaveCSS('width', '360px');
    await page.setViewportSize({ width: 1280, height: 800 });
    await expect(sidebar).toHaveCSS('width', '400px');
});

test('partial results remain visible and stale listings do not replace navigation', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = {
            core: {
                invoke: async (command, args = {}) => {
                    if (command === 'home_directory') return '/home/test';
                    if (command === 'filesystem_root') return '/';
                    if (command === 'list_directory' && args.path === '/home/test') {
                        return {
                            entries: [{ name: 'Slow', path: '/slow', isDirectory: true }],
                            failures: [{ path: '<unreadable>', message: 'denied' }]
                        };
                    }
                    if (command === 'list_directory' && args.path === '/slow') {
                        return new Promise(resolve => { window.finishSlowListing = resolve; });
                    }
                    if (command === 'list_directory' && args.path === '/fast') {
                        return {
                            entries: [{ name: 'Current.txt', path: '/fast/Current.txt', isDirectory: false }],
                            failures: []
                        };
                    }
                    throw new Error(`Unexpected command: ${command}`);
                }
            }
        };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry-name')).toHaveText('Slow');
    await expect(page.locator('.tauri-partial-warning')).toContainText('<unreadable>: denied');
    await expect(page.locator('.tauri-partial-warning unreadable')).toHaveCount(0);
    await page.getByText('Slow', { exact: true }).click();
    await expect(page.getByText('Loading folder')).toBeVisible();
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/fast');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.tauri-entry')).toHaveText('Current.txt');
    await page.evaluate(() => window.finishSlowListing({
        entries: [{ name: 'Stale.txt', path: '/slow/Stale.txt', isDirectory: false }],
        failures: []
    }));
    await expect(page.locator('.tauri-entry')).toHaveText('Current.txt');
});

test('a failed directory can be retried into an empty listing', async ({ page }) => {
    await page.addInitScript(() => {
        let attempts = 0;
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') {
                attempts++;
                if (attempts === 1) throw new Error('Permission denied');
                return { entries: [], failures: [] };
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByText('Could not open this folder')).toBeVisible();
    await expect(page.getByText('Permission denied', { exact: false }).first()).toBeVisible();
    await page.getByRole('button', { name: 'Retry' }).click();
    await expect(page.getByText('This folder is empty')).toBeVisible();
    await expect(page.locator('.tauri-entry')).toHaveCount(0);
    await expect(page.locator('.footer .msg')).toHaveText('0 items');
});

test('Cut paste consumes completed sources and Copy replaces cut intent', async ({ page }) => {
    await page.addInitScript(() => {
        window.transfers = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return true;
            if (command === 'list_directory') return { entries: [{ name: 'Alpha', path: '/home/test/Alpha', size: 5 }], failures: [] };
            if (command === 'start_copy') {
                window.transfers.push(args.moveSources);
                args.progress.onmessage({ phase: 'finished', entries: [
                    { name: 'Alpha', path: '/home/test/Alpha', size: 5 }
                ], result: {
                    completed: ['/home/test/Alpha'], movedSources: args.moveSources ? args.sources : [],
                    conflicts: [], failures: [], cancelled: false
                } });
                return '1';
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await page.keyboard.press('Control+x');
    await expect(page.locator('.footer .msg')).toHaveText('Cut 1 item.');
    await page.keyboard.press('Control+v');
    await expect(page.locator('.footer .msg')).toHaveText('Moved “Alpha” to “Home”');
    await expect(page.getByRole('button', { name: 'Paste' })).toBeDisabled();
    await page.locator('.tauri-entry').click();
    await page.getByRole('button', { name: 'Cut', exact: true }).click();
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    await expect(page.locator('.footer .msg')).toHaveText('Copied “Alpha” to “Home”');
    await expect(page.getByRole('button', { name: 'Paste' })).toBeEnabled();
    expect(await page.evaluate(() => window.transfers)).toEqual([true, false]);
});

test('cancelled move retains cut clipboard for retry', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return true;
            if (command === 'list_directory') return { entries: [{ name: 'Alpha', path: '/home/test/Alpha', size: 5 }], failures: [] };
            if (command === 'start_copy') {
                args.progress.onmessage({ phase: 'finished', result: {
                    completed: [], movedSources: [], conflicts: [], failures: [], cancelled: true
                } });
                return '2';
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await page.keyboard.press('Control+x');
    await page.keyboard.press('Control+v');
    await expect(page.locator('.footer .msg')).toContainText('Move cancelled');
    await expect(page.getByRole('button', { name: 'Paste' })).toBeEnabled();
});


test('partial move cleanup removes unsafe retry intent and asks for review', async ({ page }) => {
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return true;
            if (command === 'list_directory') return { entries: [{ name: 'Alpha', path: '/home/test/Alpha', size: 5 }], failures: [] };
            if (command === 'start_copy') {
                args.progress.onmessage({ phase: 'finished', result: {
                    completed: [], movedSources: [], reviewSources: args.sources,
                    conflicts: [], failures: [], cancelled: true
                } });
                return '3';
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.locator('.tauri-entry').click();
    await page.keyboard.press('Control+x');
    await page.keyboard.press('Control+v');
    await expect(page.locator('.footer .msg')).toContainText('review both locations');
    await expect(page.getByRole('button', { name: 'Paste' })).toBeDisabled();
});

async function statusFixture(page, withFolders = false) {
    await page.addInitScript(withFolders => {
        localStorage.removeItem('sfm.session.v1');
        window.operations = [];
        window.renameCalls = [];
        window.listCalls = [];
        window.operationChannels = [];
        window.cancelledOperations = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return true;
            if (command === 'list_directory') {
                window.listCalls.push(args.path);
                if (args.path === '/missing') throw new Error('<unavailable>');
                if (args.path === '/empty') return { entries: [], failures: [] };
                return { entries: [
                    { name: 'Alpha', path: `${args.path}/Alpha`, size: 5, isDirectory: withFolders },
                    { name: 'Beta', path: `${args.path}/Beta`, size: 5, isDirectory: withFolders },
                    { name: '.hidden', path: `${args.path}/.hidden`, isHidden: true }
                ], failures: [] };
            }
            if (command === 'rename_entry') {
                window.renameCalls.push(args);
                const path = `${args.parent}/${args.newName}`;
                return { path, entry: { name: args.newName, path, isDirectory: true } };
            }
            if (command === 'start_copy' || command === 'start_delete') {
                window.operations.push({ command, moveSources: args.moveSources, sources: args.sources });
                window.operationProgress = args.progress;
                window.operationChannels.push(args.progress);
                return String(7 + window.operationChannels.length);
            }
            if (command === 'cancel_copy' || command === 'cancel_delete') {
                window.cancelledOperations.push({ command, id: args.id });
            }
            return null;
        } } };
    }, withFolders);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(3);
}

const successfulTransfer = { phase: 'finished', result: {
    completed: ['/destination/Alpha'], movedSources: [], reviewSources: [],
    conflicts: [], failures: [], recovery: [], cancelled: false
} };

test('folder merge prompts separately for matching files and requires a fresh destination version', async ({ page }) => {
    await statusFixture(page, true);
    const source = '/home/test/Alpha';
    const destination = '/destination';
    const target = destination + '/Alpha';
    const staleMessage = 'Destination changed since the conflict was shown; paste again to review it';
    await page.evaluate(({ source, destination, target, staleMessage }) => {
        const core = window.__TAURI_INTERNALS__;
        const original = core.invoke;
        window.folderOverwriteCalls = [];
        const merge = [{ source: source + '/Report', destination: target + '/Report', expected: 'file', replace: false, incompatible: false }];
        let currentVersion = 'tree:first';
        window.changeConflictVersion = () => { currentVersion = 'tree:changed'; };
        core.invoke = async (command, args = {}) => {
            if (command === 'entry_properties' && [source, target].includes(args.path)) return { isDirectory: true };
            if (command !== 'start_copy') return original(command, args);
            const { sources, overwrites, destination: actualDestination } = args;
            window.folderOverwriteCalls.push({ sources, overwrites, destination: actualDestination });
            const result = { completed: [], conflicts: [], failures: [], cancelled: false, recovery: [] };
            let entries = [];
            if (!overwrites.length) {
                result.conflicts.push({ source, destination: target, expected: currentVersion, merge: structuredClone(merge) });
            } else if (overwrites[0].expected !== currentVersion) {
                result.failures.push({ source, message: staleMessage });
            } else {
                result.completed.push(target);
                entries = [{ name: 'Alpha', path: target, isDirectory: true, size: 12 }];
            }
            args.progress.onmessage({ phase: 'finished', result, entries });
            return 'folder-copy';
        };
    }, { source, destination, target, staleMessage });

    await page.locator(`.tauri-entry[data-path="${source}"]`).click();
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill(destination);
    await location.press('Enter');
    const folder = page.locator(`.tauri-entry[data-path="${target}"]`);
    await expect(folder).toBeVisible();

    const dialog = page.getByRole('dialog');
    const merge = dialog.getByRole('button', { name: 'Merge', exact: true });
    const overwrite = dialog.getByRole('button', { name: 'Overwrite', exact: true });
    const paste = page.getByRole('button', { name: 'Paste', exact: true });
    const readCalls = () => page.evaluate(() => window.folderOverwriteCalls);
    const request = { sources: [source], destination, overwrites: [] };
    const confirmation = (expected, replace = true) => ({ ...request, overwrites: [{ source, destination: target, expected,
        merge: [{ source: source + '/Report', destination: target + '/Report', expected: 'file', replace, incompatible: false }]
    }] });

    await paste.click();
    await expect(dialog).toBeVisible();
    await expect(dialog.locator('.bi-folder')).toHaveCount(2);
    expect(await readCalls()).toEqual([request]);
    await expect(overwrite).toHaveCount(0);
    await merge.click();
    await expect(dialog).toHaveAccessibleName('Files with the same name');
    expect(await readCalls()).toEqual([request]);
    await page.evaluate(() => window.changeConflictVersion());
    await overwrite.click();
    await expect(dialog).toBeHidden();
    await expect(page.locator('.footer .msg')).toHaveText(`Copy incomplete: ${staleMessage}`);
    await expect(folder).toHaveCount(1);
    expect(await readCalls()).toEqual([request, confirmation('tree:first')]);

    await paste.click();
    await expect(dialog).toBeVisible();
    expect(await readCalls()).toHaveLength(3);
    await merge.click();
    await dialog.getByRole('button', { name: 'Keep', exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(page.locator('.footer .msg')).toHaveAttribute('data-state', 'success');
    await expect(folder).toHaveCount(1);
    expect(await readCalls()).toEqual([request, confirmation('tree:first'), request, confirmation('tree:changed', false)]);
});

test('Cut markers follow replaced selections and view changes; Copy clears all move intent', async ({ page }) => {
    await statusFixture(page);
    await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
    await page.keyboard.press('Control+x');
    await expect(page.locator('.tauri-cut-entry')).toHaveAttribute('aria-description', 'Cut for move');
    await page.locator('.tauri-entry').filter({ hasText: 'Beta' }).click();
    await page.keyboard.press('Control+x');
    await expect(page.locator('.tauri-cut-entry')).toContainText('Beta');
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(page.locator('.tauri-cut-entry')).toHaveCount(1);
    await expect(page.locator('.tauri-cut-entry')).toContainText('Beta');
    await page.keyboard.press('Control+c');
    await expect(page.locator('.tauri-cut-entry')).toHaveCount(0);
    await page.keyboard.press('Control+v');
    expect(await page.evaluate(() => window.operations)).toEqual([
        { command: 'start_copy', moveSources: false, sources: ['/home/test/Beta'] }
    ]);
});

test('listing counts expire without reserving a footer and operation status stays visible', async ({ page }) => {
    await page.clock.install({ time: new Date('2026-01-01T00:00:00Z') });
    await page.clock.pauseAt(new Date('2026-01-01T00:00:01Z'));
    await statusFixture(page);
    const panel = page.locator('.tauri-operation-progress');
    const status = panel.locator('.msg');
    await expect(status).toHaveText('3 items');
    await expect(panel).toHaveCSS('border-radius', '8px');
    const spoken = page.locator('.tauri-spoken-status');
    const linux = await page.evaluate(() => navigator.platform.startsWith('Linux'));
    if (linux) {
        await expect(spoken).toHaveValue('3 items');
        await expect(spoken).toHaveAttribute('aria-live', 'polite');
        await expect(spoken).toHaveAttribute('tabindex', '-1');
        await expect(spoken).not.toBeEditable();
    } else {
        await expect(spoken).toHaveCount(0);
        await expect(status).toHaveAttribute('aria-live', 'polite');
    }
    const statusColor = await status.evaluate(element => getComputedStyle(element).color);
    const main = page.getByRole('region', { name: 'Folder contents' });
    const mainBox = await main.boundingBox();
    const workspaceBox = await page.locator('.tauri-workspace').boundingBox();
    const statusBox = await panel.boundingBox();
    expect(statusBox.width).toBeLessThan(120);
    await status.evaluate(node => { node.textContent = 'a'.repeat(200); });
    expect((await panel.boundingBox()).width).toBe(550);
    expect((await panel.boundingBox()).height).toBeGreaterThan(statusBox.height);
    await status.evaluate(node => { node.textContent = '3 items'; });
    expect(workspaceBox.x + workspaceBox.width - statusBox.x - statusBox.width).toBe(8);
    expect(workspaceBox.y + workspaceBox.height - statusBox.y - statusBox.height).toBe(8);
    await page.clock.fastForward(5000);
    await expect(status).toBeEmpty();
    await expect(panel).toBeHidden();
    expect(await panel.boundingBox()).toBeNull();
    expect(await main.boundingBox()).toEqual(mainBox);
    await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
    await expect(status).toHaveText('“Alpha” selected (5 bytes)');
    const beta = page.locator('.tauri-entry').filter({ hasText: 'Beta' });
    await beta.click({ modifiers: ['Control'] });
    await expect(status).toHaveText('2 items selected (10 bytes)');
    await beta.click({ modifiers: ['Control'] });
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    await expect(panel.getByRole('progressbar')).toBeVisible();
    await expect(status).toBeEmpty();
    await expect(status).toHaveAttribute('title', '');
    await expect(panel.getByRole('group')).toHaveCount(1);
    await page.setViewportSize({ width: 620, height: 520 });
    await page.clock.fastForward(20001);
    await expect(status).toContainText('The filesystem is taking too long to respond.');
    const progressText = panel.locator('.progress_status');
    await expect(progressText).toHaveCSS('white-space', 'normal');
    expect(await progressText.evaluate(element => element.scrollWidth)).toBeLessThanOrEqual(
        await progressText.evaluate(element => element.clientWidth)
    );
    await expect(panel.getByRole('button', { name: 'Cancel' })).toBeVisible();
    await page.evaluate(event => window.operationProgress.onmessage(event), successfulTransfer);
    if (linux) await expect(spoken).toHaveValue('Copied “Alpha” to “Home”');
    await expect(status).toHaveText('Copied “Alpha” to “Home”');
    await expect(status).toHaveAttribute('data-state', 'success');
    await expect(panel.getByRole('group')).toHaveCount(0);
    await expect(status).toHaveAttribute('role', 'status');
    await expect(status).toHaveAttribute('aria-atomic', 'true');
    await page.clock.fastForward(5000);
    await expect(status).toHaveText('Copied “Alpha” to “Home”');
    await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
    await page.keyboard.press('Control+x');
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/missing');
    await page.locator('.location').press('Enter');
    await expect(status).toHaveText('Could not open /missing: <unavailable>');
    await expect(status).toHaveAttribute('data-state', 'error');
    await expect(status).toHaveCSS('color', statusColor);
    await page.clock.fastForward(5000);
    await expect(status).toHaveText('Could not open /missing: <unavailable>');
});

for (const operation of ['copy', 'delete']) {
    test(`late ${operation} completion preserves the new location status`, async ({ page }) => {
        await statusFixture(page);
        await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
        if (operation === 'copy') {
            await page.keyboard.press('Control+c');
            await page.keyboard.press('Control+v');
        } else {
            await page.keyboard.press('Shift+Delete');
            await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
        }
        await page.keyboard.press('Control+l');
        await page.locator('.location').fill('/empty');
        await page.locator('.location').press('Enter');
        await expect(page.locator('.footer .msg')).toHaveText('0 items');
        const event = operation === 'copy' ? successfulTransfer : { phase: 'finished', result: {
            completed: ['Alpha'], failures: [], cancelled: false, removed: 1, total: 1
        } };
        await page.evaluate(event => window.operationProgress.onmessage(event), event);
        await expect(page.locator('.footer .msg')).toHaveText('0 items');
        await expect(page.getByRole('region', { name: 'Folder contents' })).toHaveAttribute('aria-busy', 'false');
        await expect(page.getByRole('heading', { name: 'This folder is empty' })).toBeVisible();
    });
}

test('loading and unreadable listing states expose live status and busy state', async ({ page }) => {
    await statusFixture(page);
    await page.evaluate(() => {
        const original = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = (command, args) => {
            if (command === 'list_directory' && args.path === '/slow') {
                return new Promise(resolve => { window.resolveSlow = resolve; });
            }
            if (command === 'list_directory' && args.path === '/blocked') {
                return Promise.reject({ code: 'timedOut', operation: 'list folder', path: '/blocked', message: 'The filesystem did not respond.' });
            }
            if (command === 'list_directory' && args.path === '/limited') {
                return Promise.resolve({
                    entries: [{ name: 'Read me', path: '/limited/Read me' }], failures: [],
                    capabilities: { writeEntries: false, copyInto: false, moveInto: false, overwrite: false }
                });
            }
            return original(command, args);
        };
    });
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/slow');
    await page.locator('.location').press('Enter');
    const region = page.getByRole('region', { name: 'Folder contents' });
    await expect(region).toHaveAttribute('aria-busy', 'true');
    await expect(page.locator('.footer .msg')).toHaveText('Loading /slow...');
    const heading = region.getByRole('heading', { name: 'Loading folder' });
    const spinnerAnimation = () => heading.evaluate(element => getComputedStyle(element, '::before').animationName);
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await expect.poll(spinnerAnimation).toBe('tauri-loading-spin');
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await expect.poll(spinnerAnimation).toBe('none');
    await expect(heading).toHaveClass(/tauri-loading/);
    await page.evaluate(() => window.resolveSlow({ entries: [], failures: [{ path: '/slow/<literal>', message: 'permission denied' }] }));
    await expect(region).toHaveAttribute('aria-busy', 'false');
    await expect(region.locator('.tauri-loading')).toHaveCount(0);
    await expect(page.locator('.footer .msg')).not.toHaveAttribute('data-state', 'pending');
    await expect(page.locator('.tauri-state')).toHaveAttribute('role', 'status');
    await expect(page.locator('.tauri-state')).toContainText('/slow/<literal>: permission denied');
    await expect(page.getByRole('button', { name: 'Retry', exact: true })).toBeVisible();
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/blocked');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.footer .msg')).toContainText('The filesystem did not respond.');
    await expect(region).toHaveAttribute('aria-busy', 'false');
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/limited');
    await page.locator('.location').press('Enter');
    await page.getByRole('button', { name: 'Read me', exact: true }).click();
    await expect(page.getByRole('button', { name: 'New Folder', exact: true })).toBeDisabled();
    await expect(page.locator('.tauri-trash')).toBeDisabled();
});

test('overlapping actions are blocked while independent copy, move and delete run together', async ({ page }) => {
    await statusFixture(page, true);
    const paste = page.getByRole('button', { name: 'Paste', exact: true });
    const cut = page.getByRole('button', { name: 'Cut', exact: true });
    const remove = page.locator('.tauri-trash');
    const copy = page.getByRole('button', { name: 'Copy', exact: true });
    const location = page.getByRole('combobox', { name: 'Location' });
    const open = async path => {
        await page.keyboard.press('Control+l');
        await location.fill(path);
        await location.press('Enter');
        await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName(path);
    };
    await page.locator('.tauri-entry[data-path="/home/test/Alpha"]').click();
    await copy.click();
    await paste.click();
    const first = page.getByRole('group', { name: 'Copy to /home/test', exact: true });
    await expect(first).toBeVisible();
    await expect(cut).toBeDisabled();
    await expect(remove).toBeDisabled();
    await expect(paste).toBeEnabled();
    await expect(copy).toBeEnabled();
    await page.locator('.tauri-entry-name').getByText('Beta', { exact: true }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test/Beta');
    await expect(paste).toBeEnabled();

    await open('/move-source');
    await page.locator('.tauri-entry[data-path="/move-source/Alpha"]').click();
    await expect(cut).toBeEnabled();
    await cut.click();
    await open('/move-destination');
    await paste.click();
    const second = page.getByRole('group', { name: 'Move to /move-destination', exact: true });
    await expect(second).toBeVisible();
    await open('/delete-source');
    await page.locator('.tauri-entry[data-path="/delete-source/Alpha"]').click();
    await expect(remove).toBeEnabled();
    await page.keyboard.press('Shift+Delete');
    await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
    const third = page.getByRole('group', { name: 'Delete from /delete-source', exact: true });
    await expect(third).toBeVisible();
    await expect(first).toBeVisible();
    await expect(second).toBeVisible();

    await second.getByRole('button', { name: 'Cancel' }).click();
    await expect.poll(() => page.evaluate(() => window.cancelledOperations))
        .toEqual([{ command: 'cancel_copy', id: '9' }]);
    await page.evaluate(() => window.operationChannels[1].onmessage({ phase: 'failed', cancelled: true }));
    await expect(second).toBeHidden();
    await expect(first).toBeVisible();
    await expect(third).toBeVisible();
    await page.evaluate(event => window.operationChannels[0].onmessage(event), successfulTransfer);
    await expect(first).toBeHidden();
    await page.evaluate(() => window.operationChannels[2].onmessage({ phase: 'finished', result: {
        completed: ['Alpha'], failures: [], cancelled: false, removed: 1, total: 1
    } }));
    await expect(third).toBeHidden();
    await expect(page.locator('.tauri-entry[data-path="/delete-source/Alpha"]')).toHaveCount(0);
});

test('Delete remains available for a sibling in the Copy destination', async ({ page }) => {
    await statusFixture(page, true);
    await page.locator('.tauri-entry[data-path="/home/test/Alpha"]').click();
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill('/mnt/share');
    await location.press('Enter');
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/mnt/share');
    await page.keyboard.press('Control+v');
    const copying = page.getByRole('group', { name: 'Copy to /mnt/share', exact: true });
    await expect(copying).toBeVisible();

    const remove = page.locator('.tauri-trash');
    await page.locator('.tauri-entry[data-path="/mnt/share/Alpha"]').click();
    await expect(remove).toBeDisabled();
    await page.locator('.tauri-entry[data-path="/mnt/share/Beta"]').click();
    await expect(remove).toBeEnabled();
    await page.keyboard.press('Shift+Delete');
    await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByRole('group', { name: 'Delete from /mnt/share', exact: true })).toBeVisible();
    await page.evaluate(() => window.operationChannels[1].onmessage({ phase: 'finished', result: {
        completed: ['Beta'], failures: [], cancelled: false, removed: 1, total: 1
    } }));
    await expect(page.locator('.tauri-entry[data-path="/mnt/share/Beta"]')).toHaveCount(0);
    await expect(copying).toBeVisible();
    await expect(page.locator('.tauri-entry[data-path="/mnt/share/Alpha"]')).toHaveCount(1);
});

test('Rename can update an unrelated destination sibling while Copy runs', async ({ page }) => {
    await statusFixture(page, true);
    await page.locator('.tauri-entry[data-path="/home/test/Alpha"]').click();
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill('/mnt/share');
    await location.press('Enter');
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/mnt/share');
    await page.keyboard.press('Control+v');
    const copying = page.getByRole('group', { name: 'Copy to /mnt/share', exact: true });
    await expect(copying).toBeVisible();

    const rename = page.getByRole('button', { name: 'Rename', exact: true });
    const target = page.locator('.tauri-entry[data-path="/mnt/share/Alpha"]');
    await target.click();
    await expect(rename).toBeDisabled();
    await page.evaluate(() => { window.copyTargetCard = document.querySelector('[data-path="/mnt/share/Alpha"]'); });
    await page.locator('.tauri-entry[data-path="/mnt/share/Beta"]').click();
    await expect(rename).toBeEnabled();
    const sibling = page.locator('.tauri-entry[data-path="/mnt/share/Beta"]');
    const label = sibling.locator('.tauri-entry-name');
    const detail = sibling.locator('.tauri-entry-detail').first();
    await expect(detail).toBeVisible();
    await rename.click();
    const editor = page.locator('.tauri-inline-rename');
    const name = page.getByRole('textbox', { name: 'Name', exact: true });
    const labelBounds = await label.boundingBox();
    const detailBounds = await detail.boundingBox();
    const inputBounds = await name.boundingBox();
    expect(inputBounds.x).toBe(labelBounds.x);
    expect(inputBounds.width).toBe(labelBounds.width);
    expect(inputBounds.height).toBeGreaterThan(labelBounds.height);
    expect(inputBounds.y + inputBounds.height).toBeLessThanOrEqual(detailBounds.y);
    await name.fill('Abandoned');
    await name.press('Escape');
    await expect(editor).toBeHidden();
    await expect(label).toBeVisible();
    await expect(label).toHaveText('Beta');
    await expect(detail).toBeVisible();
    await expect(sibling).toBeFocused();
    await page.keyboard.press('F2');
    await name.fill('Alpha');
    await name.press('Enter');
    await expect(editor).toContainText('A file operation already uses an overlapping path.');
    expect(await page.evaluate(() => window.renameCalls)).toEqual([]);
    await name.fill('Other');
    await name.press('Enter');
    await expect(editor).toBeHidden();
    const renamed = page.locator('.tauri-entry[data-path="/mnt/share/Other"]');
    await expect(renamed).toHaveAttribute('aria-pressed', 'true');
    await expect(renamed).toBeFocused();
    await expect(page.locator('.tauri-entry[data-path="/mnt/share/Beta"]')).toHaveCount(0);
    await expect(copying).toBeVisible();
    expect(await page.evaluate(() => ({
        calls: window.listCalls.filter(path => path === '/mnt/share').length,
        sameCard: window.copyTargetCard === document.querySelector('[data-path="/mnt/share/Alpha"]')
    }))).toEqual({ calls: 1, sameCard: true });
});

test('multiple selected names edit in listing order and save one at a time', async ({ page }) => {
    await statusFixture(page);
    const alpha = page.locator('.tauri-entry[data-path="/home/test/Alpha"]');
    const beta = page.locator('.tauri-entry[data-path="/home/test/Beta"]');
    await beta.click();
    await alpha.click({ modifiers: ['Control'] });
    const first = page.getByRole('textbox', { name: 'Name for Alpha', exact: true });
    const second = page.getByRole('textbox', { name: 'Name for Beta', exact: true });
    const editors = page.locator('.tauri-inline-rename');

    await page.keyboard.press('F2');
    await expect(editors).toHaveCount(2);
    await expect(first).toHaveAttribute('title', 'Enter to save · Esc to cancel');
    await expect(second).toHaveAttribute('title', 'Enter to save · Esc to cancel');
    await expect(first).toBeFocused();
    await expect(first).toHaveCSS('outline-style', 'none');
    const field = await first.boundingBox();
    expect(field.height).toBeGreaterThan((await alpha.locator('.tauri-entry-name').boundingBox()).height);
    const detail = await alpha.locator('.tauri-entry-detail').first().boundingBox();
    expect(field.y + field.height).toBeLessThanOrEqual(detail.y);
    expect(await first.evaluate(el => [el.selectionStart, el.selectionEnd])).toEqual([0, 5]);
    await first.fill('Discarded');
    await first.press('Tab');
    await expect(second).toBeFocused();
    await second.fill('Also discarded');
    await second.press('Escape');
    await expect(editors).toHaveCount(0);
    await expect(alpha.locator('.tauri-entry-name')).toHaveText('Alpha');
    await expect(beta.locator('.tauri-entry-name')).toHaveText('Beta');
    await expect(beta).toBeFocused();
    expect(await page.evaluate(() => window.renameCalls)).toEqual([]);

    await page.getByRole('button', { name: 'Rename', exact: true }).click();
    await expect(first).toBeFocused();
    await first.fill('First');
    await first.press('Tab');
    await second.fill('Second');
    await second.press('Shift+Tab');
    await expect(first).toHaveValue('First');
    await first.press('Enter');
    await expect(page.getByRole('button', { name: 'First', exact: true })).toBeVisible();
    await expect(first).toHaveCount(0);
    await expect(second).toBeFocused();
    await expect(second).toHaveValue('Second');
    await second.press('Enter');
    const renamed = page.getByRole('button', { name: 'Second', exact: true });
    await expect(renamed).toBeFocused();
    await expect(editors).toHaveCount(0);
    expect(await page.evaluate(() => window.renameCalls.map(({ sourceName, newName }) => [sourceName, newName])))
        .toEqual([['Alpha', 'First'], ['Beta', 'Second']]);
    expect(await page.evaluate(() => window.listCalls)).toEqual(['/home/test']);
});

test('Paste waits on overlapping paths and starts after the running copy releases them', async ({ page }) => {
    await statusFixture(page);
    await page.locator('.tauri-entry[data-path="/home/test/Alpha"]').click();
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    await page.locator('.tauri-entry[data-path="/home/test/Beta"]').click();
    await page.keyboard.press('Control+c');
    const paste = page.getByRole('button', { name: 'Paste', exact: true });
    await expect(paste).toBeEnabled();
    await paste.click();
    const waiting = page.getByRole('group', { name: 'Copy to /home/test', exact: true })
        .filter({ hasText: 'Waiting for another operation…' });
    await expect(waiting).toBeVisible();
    expect(await page.evaluate(() => window.operations.map(operation => operation.sources)))
        .toEqual([['/home/test/Alpha']]);
    await waiting.getByRole('button', { name: 'Cancel' }).click();
    await expect(waiting).toBeHidden();
    await paste.click();
    await expect(waiting).toBeVisible();

    await page.evaluate(event => window.operationChannels[0].onmessage(event), successfulTransfer);
    await expect(waiting).toBeHidden();
    const running = page.getByRole('group', { name: 'Copy to /home/test', exact: true });
    await expect(running.getByRole('progressbar')).toBeVisible();
    await expect(page.locator('.footer .msg')).toBeEmpty();
    expect(await page.evaluate(() => window.operations.map(operation => operation.sources)))
        .toEqual([['/home/test/Alpha'], ['/home/test/Beta']]);
    await page.evaluate(event => window.operationChannels[1].onmessage(event), successfulTransfer);
    await expect(running).toBeHidden();
});

test('late failed transfer from a switched or closed tab preserves current status', async ({ page }) => {
    for (const closeSource of [false, true]) {
        await statusFixture(page);
        await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
        await page.keyboard.press('Control+c');
        await page.keyboard.press('Control+v');
        await page.keyboard.press('Control+t');
        await expect(page.locator('.tauri-tab')).toHaveCount(2);
        if (closeSource) await page.locator('.tauri-tab-close').first().click();
        await expect(page.locator('.footer .msg')).toHaveText('3 items');
        await page.evaluate(() => window.operationProgress.onmessage({ phase: 'failed', message: 'old failure', cancelled: false }));
        await expect(page.locator('.footer .msg')).toHaveText('3 items');
    }
});

async function installSessionFixture(page, saved = null, fileCount = 120, layout = 'list') {
    await page.addInitScript(({ saved, fileCount, layout }) => {
        const virtual = fileCount >= 1000;
        if (virtual) {
            localStorage.setItem('sfm.view.layout', layout);
            localStorage.setItem('sfm.view.sort', 'name:asc');
        }
        if (saved !== null && !sessionStorage.getItem('session-seeded')) {
            localStorage.setItem('sfm.session.v1', typeof saved === 'string' ? saved : JSON.stringify(saved));
            sessionStorage.setItem('session-seeded', 'true');
        }
        window.sessionCalls = [];
        window.sessionPreviews = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported') return virtual;
            if (command === 'copy_supported') return false;
            if (command === 'list_directory') {
                window.sessionCalls.push(args.path);
                if (args.path === '/missing' || args.path === '/denied') throw new Error('Unavailable fixture');
                return { entries: Array.from({ length: fileCount }, (_, i) => ({
                    name: `File ${String(i).padStart(String(fileCount - 1).length, '0')}`, path: `${args.path}/file${i}`, size: i,
                    contentType: virtual && i === fileCount - 1 ? 'image/png' : undefined
                })), failures: [] };
            }
            if (command === 'image_preview') window.sessionPreviews.push(args.path);
            if (command === 'start_delete') {
                args.progress.onmessage({ phase: 'finished', result: {
                    completed: args.names, failures: [], cancelled: false, removed: args.names.length
                } });
                return '1';
            }
            return null;
        } } };
    }, { saved, fileCount, layout });
}

test('New Window routes the active folder, folder cards, and sidebar places', async ({ page, context }) => {
    const url = pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href;
    async function setup(target, startup) {
        await target.addInitScript(startup => {
            window.sfmWindowStartup = startup;
            window.openedWindows = [];
            window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
                if (command === 'home_directory') return '/home/test';
                if (command === 'filesystem_root') return '/';
                if (command === 'user_places') return [{ name: 'Documents', path: '/documents' }];
                if (command === 'list_directory') return { entries: args.path === '/home/test'
                    ? [{ name: 'Folder', path: '/home/test/folder', isDirectory: true }] : [], failures: [] };
                if (command === 'open_new_window') window.openedWindows.push(args.path);
                return null;
            } } };
        }, startup);
        await target.goto(url);
    }

    async function navigate(target, path) {
        const location = target.getByRole('combobox', { name: 'Location' });
        await target.keyboard.press('Control+l');
        await location.fill(path);
        await location.press('Enter');
        await expect(target.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', path);
    }

    await setup(page, null);
    await page.getByRole('button', { name: 'Folder', exact: true }).click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Open in New Window', exact: true }).click();
    await page.locator('.tauri-place[data-path="/documents"]').click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Open in New Window', exact: true }).click();
    await navigate(page, '/main-only');
    await page.locator('.menu-item').filter({ has: page.locator('[data-action="new-window"]') }).click();
    await page.getByRole('button', { name: 'New Window', exact: true }).press('Enter');
    await expect.poll(() => page.evaluate(() => window.openedWindows)).toEqual([
        '/home/test/folder', '/documents', '/main-only'
    ]);
    await expect(page.getByRole('tab')).toHaveCount(1);

    const secondary = await context.newPage();
    await setup(secondary, { label: 'file-window-0', path: '/home/test/folder' });
    await expect(secondary.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test/folder');
    await secondary.locator('.tauri-new-tab').click();
    await navigate(secondary, '/secondary-only');
    await expect(secondary.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/secondary-only');
    await secondary.reload();
    await expect(secondary.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/secondary-only');
    await expect(secondary.getByRole('tab')).toHaveCount(2);
    await secondary.getByRole('button', { name: 'Back', exact: true }).click();
    await expect(secondary.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test/folder');

    await page.reload();
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/main-only');
    await expect(page.getByRole('tab')).toHaveCount(1);
});

async function visitSessionPath(page, location) {
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill(location);
    await page.locator('.location').press('Enter');
    await expect(page.locator('.footer .msg')).toHaveText('120 items');
}

function savedTab(path, history = [path], historyIndex = history.length - 1) {
    return { path, history, historyIndex, filter: '', scrollTop: 0 };
}

test('session reload restores tab order, active tab, independent histories and fresh contents', async ({ page }) => {
    await installSessionFixture(page);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await visitSessionPath(page, '/a');
    await visitSessionPath(page, '/b');
    await page.keyboard.press('Alt+ArrowLeft');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
    await page.keyboard.press('Control+t');
    await visitSessionPath(page, '/second');
    await page.getByRole('tab', { name: '/a', exact: true }).click();
    await page.getByRole('textbox', { name: 'Filter files' }).fill('File 01');
    await expect(page.locator('.tauri-entry')).toHaveCount(10);
    await page.reload();
    await expect(page.locator('.tauri-tab')).toHaveCount(2);
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
    await expect(page.getByRole('textbox', { name: 'Filter files' })).toHaveText('');
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    expect(await page.evaluate(() => window.sessionCalls)).toEqual(expect.arrayContaining(['/a', '/second']));
    await page.getByRole('textbox', { name: 'Filter files' }).fill('');
    await page.locator('.tauri-entry').first().focus();
    await page.keyboard.press('Alt+ArrowRight');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/b');
    await page.getByRole('tab', { name: '/second', exact: true }).click();
    await page.keyboard.press('Alt+ArrowLeft');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
});

test('closed tabs remain closed, last tab resets Home and failed navigation keeps last successful location', async ({ page }) => {
    await installSessionFixture(page, { version: 1, activeIndex: 1, tabs: [savedTab('/a'), savedTab('/second')] });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    await page.getByRole('button', { name: 'Close /second tab', exact: true }).click();
    await expect(page.getByRole('tab', { selected: true })).toBeFocused();
    await expect.poll(() => page.evaluate(() =>
        JSON.parse(localStorage.getItem('sfm.session.v1')).tabs.map(tab => tab.path))).toEqual(['/a']);
    await page.reload();
    await expect(page.locator('.tauri-tab')).toHaveCount(1);
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/missing');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.footer .msg')).toHaveText('Could not open /missing: Unavailable fixture');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    await page.reload();
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
    await page.locator('.tauri-tab-close').click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test');
    await page.reload();
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test');
});

test('saved session filters are cleared when the app reloads', async ({ page }) => {
    const saved = { version: 1, activeIndex: 0, tabs: [{ ...savedTab('/a'), filter: 'File 01' }] };
    await installSessionFixture(page, saved);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByRole('textbox', { name: 'Filter files' })).toHaveText('');
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
});

test('active and inactive tabs have rounded corners', async ({ page }) => {
    await installSessionFixture(page, { version: 1, activeIndex: 0, tabs: [savedTab('/a'), savedTab('/b')] });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-tab-wrap[aria-selected="true"]')).toHaveCSS('border-radius', '5px 5px 0px 0px');
    const inactive = page.locator('.tauri-tab-wrap[aria-selected="false"]');
    await expect(inactive).toHaveCSS('border-radius', '5px 5px 0px 0px');
    await expect(inactive).toHaveCSS('margin', '0px');
    await expect(inactive).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('keyboard tab switching reuses views and Ctrl+W closes the active tab', async ({ page }) => {
    await installSessionFixture(page, { version: 1, activeIndex: 0, tabs: [savedTab('/a'), savedTab('/b'), savedTab('/c')] });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    const current = page.getByRole('tab', { selected: true });
    const first = page.getByRole('tab', { name: '/a', exact: true });
    await first.focus();
    await page.keyboard.press('Control+Shift+Tab');
    await expect(current).toHaveAccessibleName('/c');
    await expect(current).toBeFocused();
    await page.keyboard.press('Control+Tab');
    await expect(current).toHaveAccessibleName('/a');
    await page.keyboard.press('ArrowRight');
    await expect(current).toHaveAccessibleName('/b');
    await page.keyboard.press('End');
    await expect(current).toHaveAccessibleName('/c');
    expect(await page.evaluate(() => window.sessionCalls.slice().sort())).toEqual(['/a', '/b', '/c']);
    await page.keyboard.press('Control+w');
    await expect(page.getByRole('tab')).toHaveCount(2);
    await expect(current).toHaveAccessibleName('/b');
    await expect(current).toBeFocused();
    const close = page.locator('[data-action="close-tab"]');
    await page.locator('.menu-item').filter({ has: close }).click();
    await close.press('Enter');
    await expect(current).toHaveAccessibleName('/a');
    await page.getByRole('textbox', { name: 'Filter files' }).fill('File 010');
    await page.keyboard.press('Control+w');
    await expect(current).toHaveAccessibleName('/home/test');
    await expect(page.getByRole('textbox', { name: 'Filter files' })).toHaveText('');
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
});

test('unavailable restored folders fall back individually to Home and preserve active tab and other histories', async ({ page }) => {
    await installSessionFixture(page, { version: 1, activeIndex: 1, tabs: [savedTab('/a'), savedTab('/denied', ['/old', '/denied'])] });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-tab')).toHaveCount(2);
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test');
    await expect(page.locator('.footer .msg')).toContainText('Saved folder /denied is unavailable; opened Home instead.');
    await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('sfm.session.v1')))).toMatchObject({
        activeIndex: 1, tabs: [{ path: '/a' }, { path: '/home/test', history: ['/home/test'], historyIndex: 0 }]
    });
});

test('malformed session data cannot navigate to relative paths or corrupt history', async ({ context }) => {
    const url = pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href;
    for (const invalid of ['{bad json', JSON.stringify({ version: 9, tabs: [] }),
        JSON.stringify({ version: 1, activeIndex: 0, tabs: [savedTab('relative')] }),
        JSON.stringify({ version: 1, activeIndex: 0, tabs: [savedTab('/a', ['/different'])] }),
        JSON.stringify({ version: 1, activeIndex: -1, tabs: [savedTab('/a')] })]) {
        const probe = await context.newPage();
        await installSessionFixture(probe, invalid);
        await probe.goto(url);
        await expect(probe.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test');
        expect(await probe.evaluate(() => window.sessionCalls)).toEqual(['/home/test']);
        await probe.close();
    }
});

test('tab-owned scroll survives tab switches and reload without sharing live navigation across windows', async ({ page, context }) => {
    await installSessionFixture(page);
    const url = pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href;
    await page.goto(url);
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    await page.locator('.main').evaluate(el => { el.scrollTop = 700; });
    await page.keyboard.press('Control+t');
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    await visitSessionPath(page, '/second');
    await page.getByRole('tab', { name: '/home/test', exact: true }).click();
    await expect.poll(() => page.locator('.main').evaluate(el => el.scrollTop)).toBe(700);
    await page.reload();
    await expect.poll(() => page.locator('.main').evaluate(el => el.scrollTop)).toBe(700);
    const other = await context.newPage();
    await installSessionFixture(other);
    await other.goto(url);
    await expect(other.locator('.tauri-tab')).toHaveCount(2);
    await visitSessionPath(other, '/other');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test');
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
});

test('restore loads at most four folders at once and stale failures cannot replace newer navigation', async ({ page }) => {
    await page.addInitScript(() => {
        localStorage.setItem('sfm.session.v1', JSON.stringify({ version: 1, activeIndex: 0,
            tabs: Array.from({ length: 5 }, (_, i) => ({ path: `/slow${i}`, history: [`/slow${i}`], historyIndex: 0 })) }));
        window.started = [];
        window.pending = {};
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return false;
            if (command === 'list_directory') {
                window.started.push(args.path);
                if (args.path.startsWith('/slow')) return new Promise((resolve, reject) => { window.pending[args.path] = { resolve, reject }; });
                return { entries: [], failures: [] };
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect.poll(() => page.evaluate(() => window.started)).toEqual(['/slow0', '/slow1', '/slow2', '/slow3']);
    await page.getByRole('button', { name: 'Close /slow4 tab', exact: true }).click();
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/chosen');
    await page.locator('.location').press('Enter');
    await expect(page.getByRole('heading', { name: 'This folder is empty' })).toBeVisible();
    await page.evaluate(() => {
        window.pending['/slow0'].reject(new Error('Old unavailable folder'));
        for (let i = 1; i < 4; i++) window.pending[`/slow${i}`].resolve({ entries: [], failures: [] });
    });
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/chosen');
    expect(await page.evaluate(() => window.started)).toEqual(['/slow0', '/slow1', '/slow2', '/slow3', '/chosen']);
    await expect(page.locator('.footer .msg')).toHaveText('0 items');
});

test('session storage denial keeps navigation usable and reports the save failure', async ({ page }) => {
    await installSessionFixture(page);
    await page.addInitScript(() => {
        const get = Storage.prototype.getItem;
        const set = Storage.prototype.setItem;
        Storage.prototype.getItem = function(key) {
            if (key === 'sfm.session.v1') throw new DOMException('Storage denied', 'SecurityError');
            return get.call(this, key);
        };
        Storage.prototype.setItem = function(key, value) {
            if (key === 'sfm.session.v1') throw new DOMException('Storage denied', 'SecurityError');
            return set.call(this, key, value);
        };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(120);
    await expect(page.locator('.footer .msg')).toContainText('Could not save tab session: Storage denied');
    await visitSessionPath(page, '/a');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/a');
});

test('saved Windows drive and UNC locations use the same tab/history restoration contract', async ({ page }) => {
    const drive = 'C:\\Users\\Test\\Documents';
    const unc = '\\\\server\\share\\folder';
    await installSessionFixture(page, { version: 1, activeIndex: 1, tabs: [savedTab(drive), savedTab(unc)] });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', unc);
    await expect.poll(() => page.evaluate(() => window.sessionCalls)).toEqual(expect.arrayContaining([drive, unc]));
});

async function openQuickViewPreferences(page) {
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location' });
    await location.fill('settings:');
    await location.press('Enter');
}

test('list header column menu updates visible columns and persists them', async ({ page }) => {
    await statusFixture(page);
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    const nameHeading = page.getByRole('button', { name: /^Sort by Name/ });
    const icon = page.locator('.tauri-entry .tauri-icon-wrap').first();
    await expect(icon).toBeVisible();
    expect(Math.abs((await nameHeading.boundingBox()).x - (await icon.boundingBox()).x)).toBeLessThanOrEqual(2);
    const menu = page.getByRole('group', { name: 'Show columns' });
    await nameHeading.click({ button: 'right' });
    await expect(menu).toBeVisible();
    const clippedLabels = await menu.locator('label span').evaluateAll(labels =>
        labels.filter(label => {
            const text = document.createRange();
            text.selectNodeContents(label);
            const menu = label.closest('#col_context_menu');
            const viewportRight = menu.getBoundingClientRect().left + menu.clientWidth;
            return text.getBoundingClientRect().right > viewportRight;
        }).map(label => label.textContent));
    expect(clippedLabels).toEqual([]);
    const name = menu.getByRole('checkbox', { name: 'Name', exact: true });
    await expect(name).toBeChecked();
    await expect(name).toBeDisabled();
    await menu.getByRole('checkbox', { name: 'Modified', exact: true }).uncheck();
    await menu.getByRole('checkbox', { name: 'Type', exact: true }).check();
    await expect(page.locator('.tauri-entry [data-column="type"]')).toHaveCount(3);
    await expect(page.getByRole('button', { name: /^Sort by Modified/ })).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(menu).toHaveCount(0);
    await expect(nameHeading).toBeFocused();
    await nameHeading.press('Shift+F10');
    await expect(menu.getByRole('checkbox', { name: 'Type', exact: true })).toBeChecked();
    await page.keyboard.press('Escape');
    const headerColumns = page.locator('.tauri-list-header').first().locator('[data-column]');
    const sizeHeading = page.getByRole('button', { name: /^Sort by Size/ });
    const typeHeading = page.getByRole('button', { name: /^Sort by Type/ });
    await sizeHeading.dragTo(nameHeading);
    await expect(headerColumns).toHaveText(['Name', 'Size', 'Type']);
    const typeBounds = await typeHeading.boundingBox();
    await sizeHeading.dragTo(typeHeading, { targetPosition: { x: 8, y: typeBounds.height / 2 } });
    await expect(headerColumns).toHaveText(['Name', 'Size', 'Type']);
    await sizeHeading.dragTo(typeHeading, { targetPosition: { x: typeBounds.width - 8, y: typeBounds.height / 2 } });
    await expect(headerColumns).toHaveText(['Name', 'Type', 'Size']);
    await expect(page.locator('.footer .msg')).toHaveText('Moved Size after Type.');
    const detailColumns = page.locator('.tauri-entry').first().locator('[data-column]');
    await expect(detailColumns.first()).toHaveAttribute('data-column', 'type');
    await page.reload();
    await expect(headerColumns).toHaveText(['Name', 'Type', 'Size']);
    await expect(page.locator('.tauri-entry [data-column="type"]')).toHaveCount(3);
    await expect(page.getByRole('button', { name: /^Sort by Modified/ })).toHaveCount(0);
});

test('view preferences preserve selection, persist per-view columns/sizes and respond to storage changes', async ({ page }) => {
    await statusFixture(page);
    await page.locator('.tauri-entry').filter({ hasText: 'Alpha' }).click();
    await openQuickViewPreferences(page);
    const dialog = page.getByRole('dialog', { name: 'View preferences', exact: true });
    await expect(dialog.getByLabel('Theme', { exact: true })).toBeFocused();
    await dialog.getByLabel('Theme', { exact: true }).selectOption('light');
    await dialog.getByLabel('Grid icon size').selectOption('96');
    await dialog.getByLabel('List icon size').selectOption('48');
    const grid = dialog.getByRole('group', { name: 'Grid details' });
    const list = dialog.getByRole('group', { name: 'List columns' });
    await expect(grid.getByRole('checkbox', { name: 'Name', exact: true })).toBeDisabled();
    await expect(grid.getByRole('checkbox', { name: 'Name', exact: true })).toBeChecked();
    await grid.getByRole('checkbox', { name: 'Size', exact: true }).uncheck();
    await list.getByRole('checkbox', { name: 'Modified', exact: true }).uncheck();
    await list.getByRole('checkbox', { name: 'Type', exact: true }).check();
    await dialog.getByRole('button', { name: 'Close', exact: true }).click();
    await expect(page.getByRole('toolbar').getByRole('button', { name: 'Settings', exact: true })).toBeFocused();
    await expect(page.locator('.highlight_select')).toHaveCount(1);
    await expect(page.locator('.grid_view .tauri-entry-icon').first()).toHaveCSS('width', '96px');
    await expect(page.locator('.tauri-entry [data-column="size"]')).toHaveCount(0);
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(page.locator('.list_view .tauri-entry-icon').first()).toHaveCSS('width', '48px');
    await expect(page.getByRole('button', { name: /^Sort by Modified/ })).toHaveCount(0);
    await expect(page.locator('.tauri-entry [data-column="type"]')).toHaveCount(3);
    await expect(page.locator('.highlight_select')).toHaveCount(1);
    await page.reload();
    await expect(page.locator('.list_view .tauri-entry-icon').first()).toHaveCSS('width', '48px');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
    await openQuickViewPreferences(page);
    await expect(dialog.getByLabel('Grid icon size')).toHaveValue('96');
    await expect(grid.getByRole('checkbox', { name: 'Size', exact: true })).not.toBeChecked();
    // Cross-page storage events for file URLs are browser-dependent.
    await page.evaluate(() => {
        for (const [key, newValue] of [
            ['sfm.view.theme', 'modern-dark'],
            ['sfm.view.listIconSize', '32'],
        ]) {
            localStorage.setItem(key, newValue);
            window.dispatchEvent(new StorageEvent('storage', { key, newValue, storageArea: localStorage }));
        }
    });
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'modern-dark');
    await expect(dialog.getByLabel('Theme', { exact: true })).toHaveValue('modern-dark');
    await expect(dialog.getByLabel('List icon size')).toHaveValue('32');
    await page.keyboard.press('Escape');
    await expect(dialog).not.toBeVisible();
});

test('Startup reconnects saved shares silently and leaves authentication to manual Connect', async ({ page }) => {
    const origin = 'http://127.0.0.1:4173';
    await page.route(`${origin}/**`, route => route.fulfill({
        path: path.join(__dirname, '../frontend', new URL(route.request().url()).pathname)
    }));
    await page.addInitScript(() => {
        window.connectionCalls = [];
        window.directoryCalls = [];
        window.shareMounted = false;
        window.publicMounted = false;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'load_config') return {
                'sfm.view.theme': 'modern-dark',
                'sfm.import.electron': 'true',
                'sfm.network.profiles': '{"smb://test/docs":true,"smb://test/public":false}',
                'sfm.session.v1': JSON.stringify({ version: 1, activeIndex: 0, tabs: [
                    { path: 'smb://test/docs/sub', history: ['smb://test/docs/sub'], historyIndex: 0 },
                    { path: 'smb://test/public', history: ['smb://test/public'], historyIndex: 0 }
                ] })
            };
            if (command === 'list_devices') return [
                ...(window.shareMounted ? [{ name: 'Mounted docs', kind: 'network', mounted: true, path: 'smb://test/Docs' }] : []),
                ...(window.publicMounted ? [{ name: 'Mounted public', kind: 'network', mounted: true, path: 'smb://test/public' }] : [])
            ];
            if (command === 'list_directory') {
                window.directoryCalls.push(args.path);
                return { entries: [], failures: [] };
            }
            if (command === 'connect_network') {
                window.connectionCalls.push(args);
                if (args.address === 'smb://test/public') window.publicMounted = true;
                else if (args.reconnect) throw new Error('Authentication required');
                else if (window.connectionCalls.filter(call => !call.reconnect).length === 1) throw new Error('Authentication cancelled');
                else window.shareMounted = true;
                return args.address;
            }
            return null;
        } } };
    });
    await page.goto(`${origin}/renderer/index.html`);
    await expect(page.getByRole('heading', { name: 'Saved network connection' })).toBeVisible();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'modern-dark');
    await expect(page.getByRole('dialog', { name: 'Import Electron settings?' })).toHaveCount(0);
    const remote = page.getByRole('group', { name: 'Remote', exact: true });
    const startupCalls = ['smb://test/docs', 'smb://test/public'].map(address => ({ address, reconnect: true }));
    await expect(remote.getByRole('button', { name: 'Mounted public', exact: true })).toBeVisible();
    await expect.poll(() => page.evaluate(() => ({ connects: window.connectionCalls, directories: window.directoryCalls })))
        .toEqual({ connects: startupCalls, directories: ['smb://test/public'] });
    const unmounted = remote.getByRole('button', { name: 'test/docs (unmounted)', exact: true });
    await expect(unmounted).toBeVisible();
    await unmounted.click({ button: 'right' });
    await page.getByRole('menu', { name: 'Location actions' }).getByRole('menuitem', { name: 'Mount', exact: true }).click();
    await expect(page.getByText('Could not connect to test/docs: Authentication cancelled', { exact: true })).toBeVisible();
    await expect(unmounted).toBeEnabled();
    await page.getByRole('region', { name: 'Folder contents' }).getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(page.getByText('This folder is empty')).toBeVisible();
    await expect(unmounted).toHaveCount(0);
    await expect(remote.getByRole('button', { name: 'Mounted docs', exact: true })).toBeVisible();
    expect(await page.evaluate(() => ({ connects: window.connectionCalls, directories: window.directoryCalls })))
        .toEqual({
            connects: [...startupCalls, { address: 'smb://test/docs' }, { address: 'smb://test/docs' }],
            directories: ['smb://test/public', 'smb://test/docs/sub']
        });

    await page.reload();
    await expect(page.getByRole('heading', { name: 'Saved network connection' })).toBeVisible();
    await expect(unmounted).toBeVisible();
    await page.getByRole('button', { name: 'Network', exact: true }).click();
    const saved = page.getByRole('region', { name: 'Saved Connections' });
    await expect(saved.getByRole('button', { name: 'Open saved connection test/docs' })).toBeVisible();
    await expect(saved.getByRole('button', { name: 'Open saved connection test/public' })).toBeEnabled();
    await expect.poll(() => page.evaluate(() => window.connectionCalls)).toEqual(startupCalls);
    await unmounted.click();
    await expect(page.getByText('Could not connect to test/docs: Authentication cancelled', { exact: true })).toBeVisible();
    await unmounted.click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('smb://test/docs');
    await expect(unmounted).toHaveCount(0);
    await expect(remote.getByRole('button', { name: 'Mounted docs', exact: true })).toHaveCount(1);
});

test('File Settings opens one tab and persists view preferences', async ({ page }) => {
    await keyboardFixture(page);
    const item = page.locator('[data-action="settings"]');
    const openSettings = async () => {
        await page.locator('.menu-item').filter({ has: page.locator('[data-action="settings"]') }).click();
        await item.press('Enter');
    };
    await page.getByRole('toolbar').getByRole('button', { name: 'Settings', exact: true }).click();
    const settings = page.getByRole('region', { name: 'Settings', exact: true });
    await expect(settings).toBeVisible();
    const controlOffsets = await settings.locator('select, input[type="checkbox"]').evaluateAll(controls =>
        controls.filter(control => control.getClientRects().length).map(control => control.getBoundingClientRect().left));
    expect(controlOffsets).toEqual(controlOffsets.map(() => controlOffsets[0]));
    const checkboxSizes = await settings.locator('input[type="checkbox"]:visible').evaluateAll(controls =>
        controls.map(control => [control.offsetWidth, control.offsetHeight]));
    expect(checkboxSizes).toEqual(checkboxSizes.map(() => checkboxSizes[0]));
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('Settings');
    await settings.getByLabel('View', { exact: true }).selectOption('list');
    await settings.getByLabel('Group By').selectOption('Type');
    await settings.getByLabel('Sort By').selectOption('type');
    await settings.getByLabel('Sort Direction').selectOption('asc');
    const activeSettingsTab = page.getByRole('tab', { name: 'Settings', selected: true });
    const visibleTabBounds = await activeSettingsTab.boundingBox();
    await settings.getByLabel('Show Tab Toolbar').uncheck();
    await expect(page.locator('.tab-content-toolbar')).toBeHidden();
    expect(await activeSettingsTab.boundingBox()).toEqual(visibleTabBounds);
    await expect(page.locator('.tauri-workspace > .main')).toHaveCSS('margin-top', '8px');
    await settings.getByLabel('Show Remote Folder Sizes').check();
    await settings.getByLabel('Ctrl+Wheel Resize Icons').uncheck();
    await settings.getByLabel('Theme').selectOption('modern-dark');
    await settings.getByLabel('Show Hidden').uncheck();
    await page.getByRole('tab', { name: '/home/test', exact: true }).click();
    await expect(page.locator('.tauri-directory')).toHaveAttribute('data-view', 'list');
    const iconSize = () => page.evaluate(() => document.documentElement.style.getPropertyValue('--list-icon-size'));
    const beforeWheel = await iconSize();
    await page.locator('.main').dispatchEvent('wheel', { ctrlKey: true, deltaY: -100 });
    expect(await iconSize()).toBe(beforeWheel);
    await expect(page.locator('.tauri-group-heading').first()).toBeVisible();
    await openSettings();
    await expect(page.getByRole('tab', { name: 'Settings', exact: true })).toHaveCount(1);
    await page.reload();
    await expect(settings.getByLabel('Theme')).toHaveValue('modern-dark');
    await expect(settings.getByLabel('View', { exact: true })).toHaveValue('list');
    await expect(settings.getByLabel('Show Hidden')).not.toBeChecked();
    await expect(settings.getByLabel('Sort By')).toHaveValue('type');
    await expect(settings.getByLabel('Sort Direction')).toHaveValue('asc');
    await expect(settings.getByLabel('Show Remote Folder Sizes')).toBeChecked();
    await expect(settings.getByLabel('Ctrl+Wheel Resize Icons')).not.toBeChecked();
    await expect(page.locator('.tab-content-toolbar')).toBeHidden();
    await settings.getByLabel('Show Tab Toolbar').check();
    await expect(page.locator('.tab-content-toolbar')).toBeVisible();
    await expect(page.locator('.tauri-workspace > .main')).toHaveCSS('margin-top', '0px');
});

test('Show Remote Folder Sizes enables scanning for visible remote folders', async ({ page }) => {
    await page.addInitScript(() => {
        window.remoteScans = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/run/user/1000/gvfs/smb-share:server=test';
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return {
                entries: [{ name: 'Reports', path: args.path + '/Reports', isDirectory: true }], failures: []
            };
            if (command === 'folder_size') { window.remoteScans.push(args.path); return 1024; }
            return [];
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const size = page.getByRole('button', { name: 'Reports', exact: true }).locator('[data-column="size"]');
    await expect(size).toHaveAttribute('title', 'Unavailable for remote folders');
    expect(await page.evaluate(() => window.remoteScans)).toEqual([]);
    await page.locator('.menu-item').filter({ has: page.locator('[data-action="settings"]') }).click();
    await page.locator('[data-action="settings"]').click();
    await page.getByLabel('Show Remote Folder Sizes').check();
    await page.getByRole('tab', { name: '/run/user/1000/gvfs/smb-share:server=test' }).click();
    await expect(size).toHaveText('1.0 kB');
    expect(await page.evaluate(() => window.remoteScans)).toHaveLength(1);
});

test('packaged security policy allows loading and selecting manifest themes', async ({ page }) => {
    await statusFixture(page);
    const { csp } = require('../src-tauri/tauri.conf.json').app.security;
    await page.route('http://tauri.localhost/**', route => {
        const { pathname } = new URL(route.request().url());
        return route.fulfill({
            path: path.join(__dirname, '../frontend', pathname),
            headers: { 'Content-Security-Policy': csp },
        });
    });
    await page.goto('http://tauri.localhost/renderer/index.html');
    await expect(page.locator('.tauri-entry')).toHaveCount(3);
    await openQuickViewPreferences(page);
    const select = page.getByLabel('Theme', { exact: true });
    for (const theme of require('../frontend/renderer/styles/themes.json')) {
        await expect(select.locator(`option[value="${theme.id}"]`)).toHaveText(theme.name);
    }
    await select.selectOption('harbor');
    await expect(page.locator('.titlebar')).toHaveCSS('background-color', 'rgb(245, 247, 251)');
    await expect(page.locator('.navigation')).toHaveCSS('background-color', 'rgb(245, 247, 251)');
    await expect(page.locator('#tauri-sidebar')).toHaveCSS('background-color', 'rgb(20, 33, 56)');
    await expect(page.locator('#tauri-sidebar .tauri-place[aria-current="false"]').first()).toHaveCSS('color', 'rgb(195, 206, 224)');
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await select.selectOption('obsidian');
    await expect(page.locator('.titlebar')).toHaveCSS('border-bottom-color', 'rgb(48, 54, 63)');
    const pane = page.locator('.main');
    for (const [theme, color] of [['obsidian', 'rgb(9, 11, 14)'], ['smoked-glass', 'rgb(20, 24, 33)']]) {
        await select.selectOption(theme);
        await expect(pane).toHaveCSS('background-color', color);
        const gradient = theme === 'obsidian' ? /^linear-gradient\(155deg/ : /^radial-gradient.*linear-gradient\(150deg/;
        await expect(pane).toHaveCSS('background-image', gradient);
        await expect(pane).toHaveCSS('box-shadow', 'none');
        await expect(pane).toHaveCSS('backdrop-filter', 'none');
        await expect(page.locator('.titlebar')).not.toHaveCSS('background-image', 'none');
    }
});

test('Windows outer corners stay square after maximizing and restoring', async ({ page }) => {
    await windowsPropertyFixture(page);
    for (const maximized of [false, true, false]) {
        await page.evaluate(value => document.documentElement.classList.toggle('window-maximized', value), maximized);
        for (const selector of ['body', '.titlebar', 'body > .container']) {
            await expect(page.locator(selector)).toHaveCSS('border-radius', '0px');
        }
    }
    await expect(page.locator('#tauri-sidebar')).toHaveCSS('border-radius', '10px');
});

test('Linux theme backgrounds leave window corners transparent until maximized', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' }));
    await statusFixture(page);
    await expect(page.locator('.tauri-entry')).toHaveCount(3);
    const corners = async () => {
        const png = await page.screenshot({ omitBackground: true });
        return page.evaluate(async data => {
            const image = await createImageBitmap(new Blob([new Uint8Array(data)], { type: 'image/png' }));
            const canvas = document.createElement('canvas');
            canvas.width = image.width;
            canvas.height = image.height;
            const ctx = canvas.getContext('2d');
            ctx.drawImage(image, 0, 0);
            const alpha = (x, y) => ctx.getImageData(x, y, 1, 1).data[3];
            return [alpha(0, 0), alpha(image.width - 1, 0), alpha(0, image.height - 1),
                alpha(image.width - 1, image.height - 1)];
        }, [...png]);
    };
    for (const theme of require('../frontend/renderer/styles/themes.json')) {
        await page.addStyleTag({ path: path.join(__dirname, '../frontend/renderer', theme.path) });
        await page.evaluate(id => document.documentElement.dataset.theme = id, theme.id);
        expect(await corners(), theme.name).toEqual([0, 0, 0, 0]);
    }
    await page.evaluate(() => document.documentElement.classList.add('window-maximized'));
    expect(await corners()).toEqual([255, 255, 255, 255]);
});

test('system theme follows media changes and explicit palettes keep their chosen colors', async ({ page }) => {
    await page.emulateMedia({ colorScheme: 'dark' });
    await statusFixture(page);
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(34, 34, 34)');
    await openQuickViewPreferences(page);
    const select = page.getByLabel('Theme', { exact: true });
    await select.selectOption('light');
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await expect(page.locator('.titlebar')).toHaveCSS('background-color', 'rgb(250, 250, 251)');
    await expect(page.locator('.titlebar-btn').first()).toHaveCSS('color', 'rgb(51, 51, 56)');
    await expect(page.locator('#tauri-sidebar')).toHaveCSS('background-color', 'rgb(235, 235, 237)');
    await select.selectOption('modern-light');
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await expect(page.locator('.titlebar')).toHaveCSS('background-color', 'rgb(250, 250, 251)');
    await expect(page.locator('#tauri-sidebar')).toHaveCSS('background-color', 'rgb(235, 235, 237)');
    await expect(page.locator('#tauri-sidebar')).toHaveCSS('border-right-color', 'rgb(228, 228, 228)');
    await select.selectOption('dark');
    await page.emulateMedia({ colorScheme: 'light' });
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(34, 34, 34)');
    await select.selectOption('system');
    await expect(page.locator('html')).not.toHaveAttribute('data-theme');
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await expect(page.locator('#tauri-sidebar')).toHaveCSS('background-color', 'rgb(235, 235, 237)');
    await page.emulateMedia({ colorScheme: 'dark' });
    await expect(page.locator('.main')).toHaveCSS('background-color', 'rgb(34, 34, 34)');
});

test('native desktop theme overrides the webview preference and follows live changes', async ({ page }) => {
    const origin = 'http://127.0.0.1:4173';
    await page.emulateMedia({ colorScheme: 'dark' });
    await page.route(`${origin}/**`, route => route.fulfill({
        path: path.join(__dirname, '../frontend', new URL(route.request().url()).pathname)
    }));
    await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'load_config') return {};
            if (command === 'system_color_scheme') return 'light';
            if (command === 'list_directory') return { entries: [], failures: [] };
            if (command === 'plugin:event|listen' && args.event === 'system-theme-changed') {
                window.changeDesktopTheme = scheme => callbacks.get(args.handler)({ payload: scheme });
            }
            return [];
        } } };
        const callbacks = new Map();
        window.__TAURI_INTERNALS__.transformCallback = callback => {
            const id = callbacks.size + 1;
            callbacks.set(id, callback);
            return id;
        };
    });
    await page.goto(`${origin}/renderer/index.html`);
    const main = page.locator('.main');
    await expect(main).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await page.emulateMedia({ colorScheme: 'light' });
    await page.evaluate(() => window.changeDesktopTheme('dark'));
    await expect(main).toHaveCSS('background-color', 'rgb(34, 34, 34)');
    await openQuickViewPreferences(page);
    const preference = page.getByLabel('Theme', { exact: true });
    await preference.selectOption('modern-dark');
    await page.evaluate(() => window.changeDesktopTheme('light'));
    await expect(main).toHaveCSS('background-color', 'rgb(34, 34, 34)');
    await preference.selectOption('system');
    await page.emulateMedia({ colorScheme: 'dark' });
    await expect(main).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await page.evaluate(() => window.changeDesktopTheme(null));
    await expect(main).toHaveCSS('background-color', 'rgb(34, 34, 34)');
    await expect(preference.locator('option[value="slate"]')).toHaveText('Slate');
    await preference.selectOption('slate');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'slate');
    await expect(main).toHaveCSS('background-color', 'rgb(15, 23, 42)');
});

test('invalid preference values fall back safely, Name stays visible and wide columns scroll at minimum size', async ({ page }) => {
    await page.addInitScript(() => {
        localStorage.setItem('sfm.view.theme', 'invalid');
        localStorage.setItem('sfm.view.gridIconSize', '999999');
        localStorage.setItem('sfm.view.listIconSize', 'oops');
        localStorage.setItem('sfm.view.gridColumns', '["unknown"]');
        localStorage.setItem('sfm.view.listColumns', '[]');
    });
    await page.setViewportSize({ width: 760, height: 520 });
    await statusFixture(page);
    await openQuickViewPreferences(page);
    const dialog = page.getByRole('dialog', { name: 'View preferences', exact: true });
    await expect(dialog.getByLabel('Theme', { exact: true })).toHaveValue('system');
    await expect(dialog.getByLabel('Grid icon size')).toHaveValue('48');
    await expect(dialog.getByLabel('List icon size')).toHaveValue('24');
    const list = dialog.getByRole('group', { name: 'List columns' });
    expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
    for (const checkbox of await dialog.getByRole('checkbox').all()) {
        await expect(checkbox).toHaveCSS('width', '16px');
    }
    await expect(list.getByRole('checkbox', { checked: true })).toHaveCount(1);
    for (const checkbox of await list.getByRole('checkbox').all()) {
        if (!await checkbox.isDisabled()) await checkbox.check();
    }
    await dialog.getByRole('button', { name: 'Close', exact: true }).click();
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await expect(page.locator('.tauri-entry-name')).toHaveText(['Alpha', 'Beta', '.hidden']);
    expect(await page.locator('.main').evaluate(el => el.scrollWidth > el.clientWidth)).toBe(true);
    const toolbar = await page.locator('.tab-content-toolbar').evaluate(el => getComputedStyle(el).borderBottomWidth);
    expect(toolbar).toBe('0px');
});

test('pane scrollbars show on hover and hide when the pointer leaves the window', async ({ page }) => {
    await keyboardFixture(page);
    const sidebar = page.locator('#tauri-sidebar');
    const main = page.getByRole('region', { name: 'Folder contents' });
    const thumb = pane => pane.evaluate(element => getComputedStyle(element, '::-webkit-scrollbar-thumb').backgroundColor);
    const transparent = 'rgba(0, 0, 0, 0)';
    await sidebar.hover();
    await expect.poll(() => thumb(sidebar)).not.toBe(transparent);
    expect(await thumb(main)).toBe(transparent);

    const bounds = await sidebar.boundingBox();
    await page.mouse.move(-1, bounds.y + bounds.height / 2);
    await expect.poll(() => thumb(sidebar)).toBe(transparent);

    await main.hover();
    await expect.poll(() => thumb(main)).not.toBe(transparent);
    expect(await thumb(sidebar)).toBe(transparent);
    await page.evaluate(() => window.dispatchEvent(new Event('blur')));
    await expect.poll(() => thumb(main)).toBe(transparent);
});

async function keyboardFixture(page, delayFolderSizes = false) {
    await page.addInitScript(delayFolderSizes => {
        window.opens = []; window.listCalls = []; window.copiedSources = [];
        window.folderSizeCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'image_preview') {
                (window.videoRequests ??= []).push(args.path);
                return null;
            }
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'delete_supported' || command === 'copy_supported') return true;
            if (command === 'list_directory') {
                window.listCalls.push(args.path);
                if (args.path === 'dav://server/videos') return { entries: [
                    { name: 'Movie.MP4', isWritable: false, isSymlink: true },
                    { name: 'Film.mkv', contentType: 'application/octet-stream' },
                    { name: 'Other.mov' }, { name: 'Show.avi' }, { name: 'Clip.webm' },
                    { name: 'Stream', contentType: 'video/mp4' },
                    { name: 'Notes.mp4', contentType: 'text/plain' }
                ].map(entry => ({ ...entry, path: args.path + '/' + entry.name })), failures: [] };
                if (args.path === 'dav://server/share') return { entries: [
                    { name: 'Nested folder', path: 'dav://server/share/Nested%20folder', isDirectory: true }
                ], failures: [] };
                if (args.path === 'dav://server/share/unavailable') throw new Error('Share unavailable');
                return { entries: args.path === '/home/test' ? [
                    ...['Folder A', 'Folder B'].map(name => ({ name, path: `/home/test/${name}`, isDirectory: true, contentType: 'inode/directory' })),
                    ...Array.from({ length: 8 }, (_, i) => ({
                        name: `File ${i}.txt`, path: `/home/test/File ${i}.txt`, contentType: 'text/plain', size: i,
                        unixPermissions: { mode: 0o640, uid: 1000, gid: 1001 }
                    }))
                ] : [], failures: [] };
            }
            if (command === 'list_document_templates') {
                return { folder: '/home/test/Templates', names: ['Letter.txt'] };
            }
            if (command === 'create_document') {
                window.documentRequest = args;
                const name = 'Letter (Copy 1).txt';
                const path = args.parent + '/' + name;
                return { path, entry: { path, name } };
            }
            if (command === 'disk_usage_analyzer') {
                (window.analyzerPaths ??= []).push(args.path);
                return null;
            }
            if (command === 'start_search') {
                window.searchArgs = args;
                return 'search-1';
            }
            if (command === 'next_search') {
                if (!window.searchFirstPage) {
                    window.searchFirstPage = true;
                    return { entries: [{ name: 'Report.txt', path: '/home/test/Folder A/Report.txt' }],
                        skipped: 0, done: false, limited: false };
                }
                return new Promise(resolve => { window.finishSearch = resolve; });
            }
            if (command === 'cancel_search') {
                window.cancelledSearch = args.id;
                return null;
            }
            if (command === 'toggle_devtools') {
                window.devtoolsToggles = (window.devtoolsToggles || 0) + 1;
                return null;
            }
            if (command === 'toggle_fullscreen') {
                window.fullscreenToggles = (window.fullscreenToggles || 0) + 1;
                return null;
            }
            if (command === 'open_terminal') {
                (window.terminalPaths ??= []).push(args.path);
                return null;
            }
            if (command === 'open_with_other') {
                window.otherAppPath = args.path;
                return window.rememberedApp ?? null;
            }
            if (command === 'open_with') {
                if (args.appId) {
                    window.associatedLaunch = args;
                    return [];
                }
                return window.noAssociatedApps ? [] : [{ id: 'editor.desktop', name: 'Editor <local>' }, ...(window.extraApps ?? [])];
            }
            if (command === 'open_entry') {
                window.opens.push(args.path);
                if (window.delayOpen) return new Promise((resolve, reject) => { window.failOpen = reject; });
                return null;
            }
            if (command === 'folder_contents') return { files: 8, folders: 2 };
            if (command === 'set_entry_executable') {
                window.executableRequest = args;
                if (!args.executable) throw new Error('Permission denied');
                return { unixPermissions: { mode: 0o751, uid: 1000, gid: 1001 } };
            }
            if (command === 'entry_properties') {
                return { name: 'test', path: args.path, isDirectory: true, isReadable: true, isWritable: false };
            }
            if (command === 'complete_location') {
                if (args.path === '/home/test/Fo') return ['/home/test/Folder A/', '/home/test/Folder B/'];
                if (args.path === '/home/test/Sl') return new Promise(resolve => { window.finishLocation = resolve; });
                return [];
            }
            if (command === 'resolve_mounted_location') {
                (window.locationResolutions ??= []).push(args.address);
                if (args.address === 'smb://server/share') return '/run/user/1000/gvfs/smb-share:server=server,share=share';
                if (args.address.startsWith('dav://')) return args.address;
                return new Promise(resolve => { window.finishMount = resolve; });
            }
            if (command === 'parent_directory' && args.path === 'dav://server/share/Nested%20folder') {
                return 'dav://server/share';
            }
            if (command === 'folder_size') {
                window.folderSizeCalls.push(args.path);
                window.folderSizeRequest = args;
                if (delayFolderSizes) return new Promise(resolve => { window.finishFolderSize = resolve; });
                return 2048;
            }
            if (command === 'cancel_folder_size') {
                window.cancelledFolderSize = args.id;
                return null;
            }
            if (command === 'start_copy') { window.copiedSources = args.sources; return '10'; }
            return null;
        } } };
    }, delayFolderSizes);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.tauri-entry')).toHaveCount(10);
}

test('location editing replaces breadcrumbs and completes paths without stale options', async ({ page }) => {
    await keyboardFixture(page);
    const breadcrumbs = page.locator('.breadcrumbs');
    const location = page.getByRole('combobox', { name: 'Location', exact: true });
    await breadcrumbs.getByRole('button', { name: 'Edit location' }).click();
    await expect(breadcrumbs).toBeHidden();
    await expect(location).toBeFocused();
    await expect(location).toHaveValue('/home/test');
    for (const [value, message] of [
        ['relative/folder', 'Enter an absolute path or a location URL.'],
        ['https://example.com/folder', 'Enter an absolute path or a location URL.'],
        ['smb://user:secret@server/share', 'Enter an absolute path or a location URL.'],
        ['smb://server/share%00child', 'Enter an absolute path or a location URL.'],
        ['file:///folder%00child', 'Enter a valid local file URL.']
    ]) {
        await location.fill(value);
        await location.press('Enter');
        await expect(page.locator('.footer .msg')).toHaveText(message);
        await expect(location).toBeFocused();
    }
    expect(await page.evaluate(() => window.locationResolutions ?? [])).toEqual([]);
    expect(await page.evaluate(() => window.listCalls)).toEqual(['/home/test']);
    await location.fill('/home/test/Sl');
    await expect.poll(() => page.evaluate(() => typeof window.finishLocation)).toBe('function');
    await location.press('Escape');
    await page.evaluate(() => window.finishLocation(['/home/test/Slow']));
    await expect(breadcrumbs).toBeVisible();
    await expect(page.getByRole('listbox', { name: 'Folder suggestions' })).toBeHidden();
    await page.keyboard.press('Control+l');
    await location.fill('/home/test/Fo');
    await expect(page.getByRole('listbox', { name: 'Folder suggestions' }).getByRole('option')).toHaveCount(2);
    await location.press('ArrowDown');
    await location.press('Tab');
    await expect(location).toHaveValue('/home/test/Folder B/');
    await location.press('Enter');
    await expect(breadcrumbs.getByRole('button', { name: 'Folder B', exact: true })).toBeVisible();
    await breadcrumbs.getByRole('button', { name: 'Home', exact: true }).click({ modifiers: ['Control'] });
    await expect(page.getByRole('tab')).toHaveCount(2);
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test');
    await page.keyboard.press('Control+l');
    await location.fill('file:///other%20folder');
    await location.press('Enter');
    await expect(breadcrumbs.getByRole('button', { name: 'other folder', exact: true })).toBeVisible();
    await page.keyboard.press('Control+l');
    await location.fill('smb://server/old');
    await location.press('Enter');
    await expect.poll(() => page.evaluate(() => typeof window.finishMount)).toBe('function');
    await location.fill('smb://server/share');
    await location.press('Enter');
    const mounted = '/run/user/1000/gvfs/smb-share:server=server,share=share';
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName(mounted);
    await page.evaluate(() => window.finishMount('/stale-mount'));
    expect(await page.evaluate(() => window.listCalls)).not.toContain('/stale-mount');
});

test('provider URI navigation browses child folders and preserves history on failure', async ({ page }) => {
    await keyboardFixture(page);
    const location = page.getByRole('combobox', { name: 'Location', exact: true });
    const enterLocation = async value => {
        await page.keyboard.press('Control+l');
        await location.fill(value);
        await location.press('Enter');
    };
    const card = page.locator('.tauri-entry').filter({ hasText: 'Nested folder' });
    const activeTab = page.getByRole('tab', { selected: true });
    const root = 'dav://server/share';
    const child = root + '/Nested%20folder';
    await enterLocation(root);
    await expect(card).toBeVisible();
    await card.dblclick();
    await expect(activeTab).toHaveAccessibleName(child);
    await expect(page.locator('.breadcrumbs').getByRole('button', { name: 'Nested folder' })).toBeVisible();
    await page.getByRole('button', { name: 'Up One Level' }).click();
    await expect(card).toBeVisible();
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await expect(activeTab).toHaveAccessibleName(child);
    await page.getByRole('button', { name: 'Forward', exact: true }).click();
    await expect(card).toBeVisible();
    await enterLocation(root + '/unavailable');
    await expect(page.getByText('Share unavailable', { exact: false })).toBeVisible();
    await expect(activeTab).toHaveAccessibleName(root);
    await expect(card).toBeVisible();
});

test('provider URI search and directory changes keep separate results and folder snapshots', async ({ page }) => {
    await page.addInitScript(() => {
        const root = 'dav://test/share';
        const callbacks = new Map();
        let watcher;
        window.remoteNames = ['Before.txt'];
        window.watches = [];
        window.notifyProvider = () => callbacks.get(watcher)({
            event: 'directory-changed', payload: { path: root, renames: [] }, id: watcher
        });
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'resolve_mounted_location') return args.address;
            if (command === 'plugin:event|listen' && args.event === 'directory-changed') {
                watcher = args.handler;
                return watcher;
            }
            if (command === 'watch_directories') window.watches.push(args.paths);
            if (command === 'list_directory') return {
                entries: args.path === root ? window.remoteNames.map(name => ({ name, path: `${root}/${name}` })) : [],
                failures: window.partialProviderList && args.path === root ? [{ path: root, message: 'Timed out' }] : []
            };
            if (command === 'start_search') {
                window.providerSearch = args;
                return '1';
            }
            if (command === 'next_search') return {
                entries: [{ name: 'Report.txt', path: `${root}/nested/Report.txt` }], skipped: 0, done: true
            };
            return null;
        } } };
        window.__TAURI_INTERNALS__.transformCallback = callback => {
            const id = callbacks.size + 1;
            callbacks.set(id, callback);
            return id;
        };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location', exact: true });
    await location.fill('dav://test/share');
    await location.press('Enter');
    const before = page.getByRole('button', { name: 'Before.txt', exact: true });
    await expect(before).toBeVisible();
    await expect.poll(() => page.evaluate(() => window.watches.at(-1))).toEqual(['dav://test/share']);

    await page.evaluate(() => {
        window.remoteNames = [];
        window.partialProviderList = true;
        window.notifyProvider();
    });
    await expect(page.getByText('1 item(s) could not be read', { exact: false })).toBeVisible();
    await expect(before).toBeVisible();

    await page.keyboard.press('Control+f');
    const search = page.getByRole('searchbox', { name: 'Search filenames' });
    await search.fill('report');
    await search.press('Enter');
    const report = page.getByRole('button', { name: 'Report.txt', exact: true });
    await expect(report).toBeVisible();
    expect(await page.evaluate(() => window.providerSearch.path)).toBe('dav://test/share');

    await page.evaluate(() => {
        window.partialProviderList = false;
        window.remoteNames = ['After.txt'];
        window.notifyProvider();
    });
    await expect(report).toBeVisible();
    await page.getByRole('button', { name: 'Close Search' }).click();
    await expect(page.getByRole('button', { name: 'After.txt', exact: true })).toBeVisible();
    await expect(before).toHaveCount(0);
});

test('grid arrows follow rows; grouped ranges contract and Ctrl navigation only changes focus', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await keyboardFixture(page);
    const cards = page.locator('.tauri-entry');
    await cards.nth(0).click();
    await page.keyboard.press('ArrowDown');
    await expect(cards.nth(4)).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(cards.nth(0)).toBeFocused();
    await page.setViewportSize({ width: 760, height: 520 });
    await page.keyboard.press('ArrowDown');
    await expect(cards.nth(2)).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(cards.nth(0)).toBeFocused();
    await page.setViewportSize({ width: 1280, height: 800 });
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await cards.nth(0).focus();
    await page.keyboard.press('ArrowDown');
    const file0 = cards.filter({ hasText: 'File 0.txt' });
    const file4 = cards.filter({ hasText: 'File 4.txt' });
    await expect(file0).toBeFocused();
    await page.keyboard.press('Shift+ArrowDown');
    await expect(file4).toBeFocused();
    await expect(page.locator('.highlight_select')).toHaveCount(5);
    await page.keyboard.press('Shift+ArrowUp');
    await expect(file0).toBeFocused();
    await expect(page.locator('.highlight_select')).toHaveCount(1);
    await page.keyboard.press('Control+ArrowRight');
    await expect(cards.filter({ hasText: 'File 1.txt' })).toBeFocused();
    await expect(page.locator('.highlight_select .tauri-entry-name')).toHaveText('File 0.txt');
    await page.keyboard.press('Control+Space');
    await expect(page.locator('.highlight_select')).toHaveCount(2);
    await page.keyboard.press('End');
    await expect(cards.filter({ hasText: 'File 7.txt' })).toBeFocused();
    await page.keyboard.press('Home');
    await expect(cards.nth(0)).toBeFocused();
});

test('page navigation scrolls the focused file into view and list arrows step one row', async ({ page }) => {
    await installSessionFixture(page);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const cards = page.locator('.tauri-entry');
    await expect(cards).toHaveCount(120);
    await cards.first().click();
    await page.keyboard.press('PageDown');
    expect(await page.locator('.main').evaluate(el => el.scrollTop)).toBeGreaterThan(0);
    await page.keyboard.press('End');
    await expect(cards.last()).toBeFocused();
    await page.keyboard.press('Home');
    await expect(cards.first()).toBeFocused();
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await cards.first().focus();
    await page.keyboard.press('ArrowDown');
    await expect(cards.nth(1)).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(cards.first()).toBeFocused();
});

test('drag selection retains virtual list items while autoscrolling', async ({ page }) => {
    await installSessionFixture(page, null, 1200);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const folder = page.getByRole('region', { name: 'Folder contents' });
    const first = folder.getByRole('button', { name: 'File 0000', exact: true });
    await expect(first).toBeVisible();
    const bounds = await folder.boundingBox();
    const row = await first.boundingBox();
    await page.mouse.move(bounds.x + 4, row.y + 3);
    await page.mouse.down();
    await page.mouse.move(row.x + 80, bounds.y + bounds.height - 4, { steps: 10 });
    await expect.poll(() => folder.evaluate(el => el.scrollTop)).toBeGreaterThan(650);
    await expect(first).toHaveCount(0);
    await page.mouse.up();
    await expect(page.locator('.selection-rectangle')).toBeHidden();
    await expect(folder.locator('.tauri-entry[aria-pressed="true"]').first()).toBeVisible();
    await folder.evaluate(el => el.scrollTo({ top: 0, behavior: 'instant' }));
    await expect(first).toHaveAttribute('aria-pressed', 'true');
    await expect(folder.getByRole('button', { name: 'File 0005', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

for (const layout of ['grid', 'list']) {
    test(`virtual directory benchmark preserves focus and selection in ${layout}`, async ({ page }) => {
        await page.setViewportSize({ width: 1280, height: 800 });
        await installSessionFixture(page, null, 10001, layout);
        const main = page.locator('.main');
        const first = main.getByRole('button', { name: 'File 00000', exact: true });
        const last = main.getByRole('button', { name: 'File 10000', exact: true });
        const start = Date.now();
        await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
        await first.click();
        const ready = Date.now();
        await expect(last).toHaveCount(0);
        await page.keyboard.press('Shift+End');
        await expect(last).toBeFocused();
        await expect(last).toHaveAttribute('aria-pressed', 'true');
        await expect(first).toHaveCount(0);
        const mounted = await main.locator('.tauri-entry').count();
        expect(mounted).toBeLessThan(120);
        console.log(`${layout} 10001 entries: load to click ${ready - start} ms, range selection ${Date.now() - ready} ms, ${mounted} mounted`);
        await page.keyboard.press('Shift+Home');
        await expect(first).toBeFocused();
        await expect(first).toHaveAttribute('aria-pressed', 'true');
        await expect(last).toHaveCount(0);
    });
}

test('large lists mount a bounded range and preserve selection, previews and tab scroll', async ({ page }) => {
    await installSessionFixture(page, { version: 1, activeIndex: 0, tabs: [savedTab('/a'), savedTab('/second')] }, 1001);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await expect(page.locator('.footer .msg')).toHaveText('1,001 items');
    const main = page.locator('.main');
    const cards = main.locator('.tauri-entry');
    const first = main.getByRole('button', { name: 'File 0000', exact: true });
    const last = main.getByRole('button', { name: 'File 1000', exact: true });
    const beforeLast = main.getByRole('button', { name: 'File 0999', exact: true });
    await expect(first).toBeVisible();
    await expect(last).toHaveCount(0);
    expect(await page.evaluate(() => window.sessionPreviews)).toEqual([]);
    await first.click();
    await page.keyboard.press('Shift+End');
    await expect(last).toBeFocused();
    await expect(last).toHaveAttribute('aria-pressed', 'true');
    await expect(beforeLast).toHaveAttribute('aria-pressed', 'true');
    await expect(first).toHaveCount(0);
    expect(await cards.count()).toBeLessThan(60);
    await expect.poll(() => page.evaluate(() => window.sessionPreviews)).toContain('/a/file1000');
    const bottom = await main.evaluate(el => el.scrollTop);
    expect(bottom).toBeGreaterThan(1000);
    const retainedRow = await last.elementHandle();

    await page.getByRole('tab', { name: '/second', exact: true }).click();
    await expect(first).toHaveAttribute('aria-pressed', 'false');
    await page.getByRole('tab', { name: '/a', exact: true }).click();
    await expect(last).toHaveAttribute('aria-pressed', 'true');
    expect(await last.evaluate((row, previous) => row === previous, retainedRow)).toBe(true);
    expect(await page.evaluate(() => window.sessionCalls.filter(path => path === '/a'))).toEqual(['/a']);
    expect(await main.evaluate(el => el.scrollTop)).toBe(bottom);
    await main.evaluate(el => { el.scrollTop = 0; });
    await expect(first).toHaveAttribute('aria-pressed', 'true');
    await expect(last).toHaveCount(0);
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('File 1000');
    await expect(cards).toHaveCount(1);
    await expect(last).toHaveAttribute('aria-pressed', 'true');
    await filter.fill('');
    await first.focus();
    await page.keyboard.press('End');
    await page.keyboard.press('F2');
    const inlineName = page.getByRole('textbox', { name: 'Name', exact: true });
    await expect(inlineName).toHaveValue('File 1000');
    await inlineName.press('Escape');
    await expect(last).toBeFocused();
    await page.keyboard.press('Shift+Delete');
    await page.getByRole('dialog', { name: 'Delete permanently?' }).getByRole('button', { name: 'Delete' }).click();
    await expect(page.locator('.footer .msg')).toHaveText('Deleted 1 item.');
    await expect(last).toHaveCount(0);
    await expect(beforeLast).toBeVisible();
});

test('list views use fixed column widths even with previously saved resize values', async ({ page }) => {
    await page.addInitScript(() => localStorage.setItem('sfm.view.listColumnWidths', '{"name":450,"size":350}'));
    await installSessionFixture(page, null, 1001);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const sizeCells = page.locator('.tauri-entry [data-column="size"]');
    await expect(sizeCells.first()).toHaveCSS('width', '110px');
    await expect(page.getByRole('separator', { name: /^Resize .* column$/ })).toHaveCount(0);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(sizeCells.first()).toHaveCSS('width', '110px');
    await page.getByRole('textbox', { name: 'Filter files' }).fill('File 0999');
    await expect(sizeCells).toHaveCount(1);
    await expect(sizeCells.first()).toHaveCSS('width', '110px');
});

test('large grids virtualize rows and follow responsive columns during keyboard navigation', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await installSessionFixture(page, null, 1001, 'grid');
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const main = page.locator('.main');
    const cards = main.locator('.tauri-entry');
    const file = index => main.getByRole('button', { name: `File ${String(index).padStart(4, '0')}`, exact: true });
    await expect(file(0)).toBeVisible();
    await expect(file(1000)).toHaveCount(0);
    expect(await cards.count()).toBeLessThan(120);
    await file(0).focus();
    await page.keyboard.press('ArrowDown');
    await expect(file(4)).toBeFocused();
    await page.keyboard.press('Home');
    const chromeWidth = await main.evaluate(el => innerWidth - el.clientWidth);
    const firstRowCount = () => cards.evaluateAll(items =>
        items.findIndex(item => item.getBoundingClientRect().top > items[0].getBoundingClientRect().top)
    );
    for (const paneWidth of [491, 492, 729, 730, 967, 968, 1205, 1206, 1443, 1444, 1681, 1682, 1919, 1920]) {
        const columns = Math.floor((paneWidth - 16) / 238);
        await page.setViewportSize({ width: chromeWidth + paneWidth, height: 800 });
        await expect.poll(firstRowCount).toBe(columns);
        const { width } = await file(0).boundingBox();
        expect(width).toBeGreaterThanOrEqual(225);
        expect(width).toBeLessThanOrEqual(250);
        await page.keyboard.press('ArrowDown');
        await expect(file(columns)).toBeFocused();
        await page.keyboard.press('Home');
    }
    const handle = page.getByRole('separator', { name: 'Resize sidebar' });
    await handle.press('End');
    await expect.poll(firstRowCount).toBe(7);
    await handle.press('Home');
    await expect.poll(firstRowCount).toBe(8);
    await file(0).focus();
    await page.setViewportSize({ width: 760, height: 520 });
    await expect.poll(firstRowCount).toBe(2);
    await page.keyboard.press('ArrowDown');
    await expect(file(2)).toBeFocused();
    await page.keyboard.press('Home');
    await page.keyboard.press('Shift+End');
    await expect(file(1000)).toBeFocused();
    await expect(file(1000)).toHaveAttribute('aria-pressed', 'true');
    await expect(file(999)).toHaveAttribute('aria-pressed', 'true');
    await expect(file(0)).toHaveCount(0);
    expect(await cards.count()).toBeLessThan(120);
    await expect.poll(() => page.evaluate(() => window.sessionPreviews)).toContain('/home/test/file1000');
});

for (const layout of ['grid', 'list']) {
    test(`large grouped ${layout} views preserve headings and selection across virtual sections`, async ({ page }) => {
        await page.setViewportSize({ width: 1280, height: 800 });
        await installSessionFixture(page, null, 1001, layout);
        await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
        await chooseToolbarViewOption(page, 'Group By', 'Type');
        const main = page.locator('.main');
        const cards = main.locator('.tauri-entry');
        const headings = main.locator('.tauri-group-heading');
        const image = main.getByRole('button', { name: 'File 1000', exact: true });
        const first = main.getByRole('button', { name: 'File 0000', exact: true });
        const last = main.getByRole('button', { name: 'File 0999', exact: true });
        await expect(headings).toHaveText(['Images', 'Other']);
        await expect(last).toHaveCount(0);
        expect(await cards.count()).toBeLessThan(120);
        await image.focus();
        await page.keyboard.press('Shift+ArrowDown');
        await expect(first).toBeFocused();
        await expect(image).toHaveAttribute('aria-pressed', 'true');
        await expect(first).toHaveAttribute('aria-pressed', 'true');
        await page.keyboard.press('Shift+End');
        await expect(last).toBeFocused();
        await expect(last).toHaveAttribute('aria-pressed', 'true');
        await expect(image).toHaveCount(0);
        await expect(headings).toHaveText(['Images', 'Other']);
        expect(await cards.count()).toBeLessThan(120);
        await page.getByRole('textbox', { name: 'Filter files' }).fill('File 0999');
        await expect(headings).toHaveText(['Other']);
        await expect(cards).toHaveCount(1);
        await expect(last).toHaveAttribute('aria-pressed', 'true');
    });
}

test('single-click targets and keyboard open files once; stale open errors stay owned', async ({ page }) => {
    await keyboardFixture(page);
    const file = page.locator('.tauri-entry').filter({ hasText: 'File 0.txt' });
    await file.focus();
    await page.keyboard.press('Enter');
    await expect(page.locator('.footer .msg')).toHaveText('Opened File 0.txt.');
    await file.dblclick({ position: { x: 2, y: 2 } });
    await file.locator('.tauri-icon-wrap').dblclick();
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    const name = file.locator('.tauri-entry-name');
    const nameCell = await name.boundingBox();
    expect(nameCell.width).toBeGreaterThan(100);
    const endOfNameCell = { x: nameCell.width - 2, y: nameCell.height / 2 };
    await name.hover({ position: endOfNameCell });
    await expect(name).toHaveCSS('text-decoration-line', 'underline');
    await name.click({ position: endOfNameCell });
    await name.click({ modifiers: ['Control'] });
    expect(await page.evaluate(() => window.opens)).toEqual(Array(4).fill('/home/test/File 0.txt'));
    await page.evaluate(() => { window.delayOpen = true; });
    await file.focus();
    await page.keyboard.press('Enter');
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/other');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.footer .msg')).toHaveText('0 items');
    await page.evaluate(() => window.failOpen(new Error('old failure')));
    await expect(page.locator('.footer .msg')).toHaveText('0 items');
    await page.keyboard.press('Alt+ArrowLeft');
    await expect(page.locator('.tauri-entry')).toHaveCount(10);
    await page.locator('.tauri-entry').filter({ hasText: 'Folder A' }).focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test/Folder A');
    expect(await page.evaluate(() => window.opens.length)).toBe(5);
});

test('Properties opens a tab with folder contents, selected entries, and executable permissions', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' }));
    await keyboardFixture(page);
    const toolbar = page.locator('.tauri-properties');
    const properties = page.getByRole('region', { name: 'Properties', exact: true });
    const menu = page.locator('.menu-item').filter({ has: page.locator('[data-action="properties"]') });
    const closeProperties = () => page.getByRole('button', { name: 'Close Properties tab', exact: true }).click();

    await menu.click();
    await menu.getByRole('button', { name: 'Properties', exact: true }).press('Enter');
    await expect(page.getByRole('tab', { name: 'Properties', selected: true })).toBeFocused();
    await expect(properties.locator('dd')).toContainText(['/home/test', 'Folder', '2 folders, 8 files (10 items)']);
    await expect(properties.getByRole('status')).toHaveText('2.0 kB');
    const alignment = await properties.locator('.tauri-properties-basic dt').evaluateAll(terms => {
        const textBounds = node => {
            const range = document.createRange();
            range.selectNode(node);
            return range.getBoundingClientRect();
        };
        const path = terms.find(term => term.textContent === 'Path');
        const columns = [textBounds(path.firstChild).left, textBounds(path.nextElementSibling.firstChild).left];
        return terms.filter(term => ['Contents', 'Size'].includes(term.textContent)).map(term => {
            const value = term.nextElementSibling;
            const labelBounds = textBounds(term.firstChild);
            const valueBounds = textBounds((value.querySelector('[role="status"]') || value.firstElementChild).firstChild);
            return [labelBounds.left - columns[0], valueBounds.left - columns[1], valueBounds.top - labelBounds.top];
        });
    });
    expect(alignment).toEqual([[0, 0, 0], [0, 0, 0]]);
    const viewport = page.viewportSize();
    await page.setViewportSize({ width: 1600, height: viewport.height });
    const panelStyle = panel => panel.evaluate(element => ({
        width: element.getBoundingClientRect().width,
        background: getComputedStyle(element).backgroundColor
    }));
    const propertiesPanel = await panelStyle(properties.getByRole('article').first());
    expect(propertiesPanel.width).toBeCloseTo((await properties.boundingBox()).width - 40, 0);
    await page.locator('#tauri-sidebar').getByRole('button', { name: 'Network', exact: true }).click();
    const networkPanel = page.getByRole('tabpanel', { name: 'Connect' }).locator('.tauri-network-form');
    await expect(networkPanel).toBeVisible();
    expect(propertiesPanel).toEqual(await panelStyle(networkPanel));
    await page.getByRole('button', { name: 'Close Network tab', exact: true }).click();
    await page.getByRole('tab', { name: 'Properties', exact: true }).click();
    await page.setViewportSize(viewport);
    expect(await page.evaluate(() => window.folderSizeCalls)).toContain('/home/test');
    await properties.getByRole('button', { name: 'Open With…', exact: true }).click();
    expect(await page.evaluate(() => window.otherAppPath)).toBe('/home/test');
    await closeProperties();
    await expect(page.getByRole('tab', { name: '/home/test', selected: true })).toBeFocused();

    await page.getByRole('button', { name: 'File 0.txt', exact: true }).click({ modifiers: ['Shift'] });
    await page.getByRole('button', { name: 'File 1.txt', exact: true }).click({ modifiers: ['Control'] });
    await toolbar.click();
    const cards = properties.getByRole('article');
    await expect(cards).toHaveCount(2);
    const first = cards.first();
    await expect(first.locator('dd')).toContainText(['File 0.txt', '/home/test/File 0.txt', 'text/plain', '1 file', '0 bytes']);
    await expect(cards.last().locator('dd').first()).toHaveText('File 1.txt');
    await expect(first.getByRole('heading', { name: 'Permissions' })).toBeVisible();
    await page.setViewportSize({ width: 1600, height: viewport.height });
    const [basic, access] = await first.locator(':scope > section').evaluateAll(sections =>
        sections.map(section => section.getBoundingClientRect().toJSON()));
    expect(access.left).toBeGreaterThan(basic.right);
    expect(access.top).toBe(basic.top);
    await page.setViewportSize({ width: 700, height: viewport.height });
    const [details, permissions] = await first.locator(':scope > section').evaluateAll(sections =>
        sections.map(section => section.getBoundingClientRect().toJSON()));
    expect(permissions.top).toBeGreaterThanOrEqual(details.bottom);
    expect(await first.evaluate(card => card.scrollWidth <= card.clientWidth)).toBe(true);
    await page.setViewportSize(viewport);
    await first.getByRole('button', { name: 'Open With…', exact: true }).click();
    expect(await page.evaluate(() => window.otherAppPath)).toBe('/home/test/File 0.txt');
    const executable = first.getByRole('checkbox', { name: 'Allow executing file as program' });
    await expect(executable).not.toBeChecked();
    await executable.check();
    await expect(first.getByText('0751', { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.executableRequest)).toEqual({
        path: '/home/test/File 0.txt', executable: true
    });
    await executable.click();
    await expect(first.getByRole('status')).toHaveText('Could not change permissions: Permission denied');
    await expect(executable).toBeChecked();
    await page.getByRole('tab', { name: '/home/test', exact: true }).click();
    await expect(page.locator('.tauri-entry[aria-pressed="true"]')).toHaveCount(2);
    await page.getByRole('tab', { name: 'Properties', exact: true }).click();
    await expect(cards).toHaveCount(2);
    await closeProperties();
    await expect(page.getByRole('tab', { name: '/home/test', selected: true })).toBeFocused();
});

test('Properties can cancel and recalculate folder size without showing a late result', async ({ page }) => {
    await page.addInitScript(() => localStorage.setItem('sfm.view.gridColumns', '["name"]'));
    await keyboardFixture(page, true);
    await page.locator('.tauri-properties').click();
    const properties = page.getByRole('region', { name: 'Properties', exact: true });
    await expect.poll(() => page.evaluate(() => window.folderSizeRequest?.path)).toBe('/home/test');
    const firstId = await page.evaluate(() => window.folderSizeRequest.id);
    await properties.getByRole('button', { name: 'Cancel size calculation' }).click();
    await expect.poll(() => page.evaluate(() => window.cancelledFolderSize)).toBe(firstId);
    await page.evaluate(() => window.finishFolderSize(1024));
    await expect(properties.getByRole('status')).toHaveText('Calculation cancelled');
    await properties.getByRole('button', { name: 'Recalculate size' }).click();
    await expect.poll(() => page.evaluate(() => window.folderSizeRequest.id)).not.toBe(firstId);
    await page.evaluate(() => window.finishFolderSize(2048));
    await expect(properties.getByRole('status')).toHaveText('2.0 kB');
    await expect(properties.getByRole('button', { name: 'Cancel size calculation' })).toBeHidden();
});

test('a selected folder opens in a new tab from the menu or keyboard', async ({ page }) => {
    await keyboardFixture(page);
    const folder = page.getByRole('button', { name: 'Folder A', exact: true });
    await folder.click({ position: { x: 2, y: 2 } });
    const action = page.locator('[data-action="open-folder-in-tab"]');
    await page.locator('.menu-item').filter({ has: action }).click();
    await action.press('Enter');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test/Folder A');
    const original = page.getByRole('tab', { name: '/home/test', exact: true });
    await original.click();
    await expect(folder).toHaveAttribute('aria-pressed', 'true');
    const folderB = page.getByRole('button', { name: 'Folder B', exact: true });
    await folderB.focus();
    await page.keyboard.press('Control+Enter');
    await expect(page.getByRole('tab', { selected: true })).toHaveAttribute('aria-label', '/home/test/Folder B');
    await expect(page.getByRole('tab')).toHaveCount(3);
});

test('folder sizes update each card as its background scan completes', async ({ page }) => {
    await page.addInitScript(() => localStorage.setItem('sfm.view.sort', 'size:asc'));
    await keyboardFixture(page, true);
    const folderA = page.getByRole('button', { name: 'Folder A', exact: true }).locator('[data-column="size"]');
    const folderB = page.getByRole('button', { name: 'Folder B', exact: true }).locator('[data-column="size"]');
    await expect.poll(() => page.evaluate(() => window.folderSizeCalls)).toEqual(['/home/test/Folder A']);
    await expect(folderA).toHaveText('-');
    await expect(folderB).toHaveText('-');
    await page.evaluate(() => window.finishFolderSize(2048));
    await expect(folderA).toHaveText('2.0 kB');
    await expect(folderB).toHaveText('-');
    await expect.poll(() => page.evaluate(() => window.folderSizeCalls)).toEqual(['/home/test/Folder A', '/home/test/Folder B']);
    await page.evaluate(() => window.finishFolderSize(1024));
    await expect(folderB).toHaveText('1.0 kB');
    const names = page.locator('.tauri-entry-name');
    await expect(names.nth(0)).toHaveText('Folder B');
    await expect(names.nth(1)).toHaveText('Folder A');
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await expect(folderA).toHaveText('2.0 kB');
    await expect(folderB).toHaveText('1.0 kB');
    await chooseToolbarViewOption(page, 'Sort By', 'size:desc');
    await expect(names.nth(0)).toHaveText('Folder A');
    await expect(names.nth(1)).toHaveText('Folder B');
    expect(await page.evaluate(() => window.folderSizeCalls)).toHaveLength(2);
});

test('filtered selection routes Copy to visible entries and text fields keep their editing keys', async ({ page }) => {
    await keyboardFixture(page);
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('File 1');
    await page.keyboard.press('Control+a'); // edit the filter, not the file selection
    await expect(page.locator('.highlight_select')).toHaveCount(0);
    await page.locator('.tauri-entry').focus();
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    expect(await page.evaluate(() => window.copiedSources)).toEqual(['/home/test/File 1.txt']);
});

test('file context menu preserves a selected group and routes supported actions', async ({ page }) => {
    await keyboardFixture(page);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    const file = index => page.getByRole('button', { name: `File ${index}.txt`, exact: true });
    const menu = page.getByRole('menu', { name: 'File actions' });
    await file(0).click({ position: { x: 2, y: 2 } });
    await file(1).click({ modifiers: ['Control'] });
    await file(0).click({ button: 'right' });
    await expect(menu).toBeVisible();
    await expect(menu.getByRole('menuitem', { name: 'Open', exact: true })).toBeDisabled();
    await expect(menu.getByRole('menuitem', { name: 'Open With', exact: true })).toBeDisabled();
    await menu.getByRole('menuitem', { name: 'Rename', exact: true }).click();
    const firstName = page.getByRole('textbox', { name: 'Name for File 0.txt', exact: true });
    await expect(firstName).toBeFocused();
    expect(await firstName.evaluate(el => [el.selectionStart, el.selectionEnd])).toEqual([0, 6]);
    await firstName.press('Escape');
    await file(0).click({ button: 'right' });
    await menu.getByRole('menuitem', { name: 'Copy', exact: true }).click();
    await expect(menu).toBeHidden();
    await expect(file(0)).toBeFocused();
    await page.keyboard.press('Control+v');
    expect(await page.evaluate(() => window.copiedSources))
        .toEqual(['/home/test/File 0.txt', '/home/test/File 1.txt']);
});

test('Open With launches the chosen associated app for one file', async ({ page }) => {
    await keyboardFixture(page);
    const file = page.getByRole('button', { name: 'File 0.txt', exact: true });
    await file.focus();
    await page.keyboard.press('Shift+F10');
    const trigger = page.getByRole('menuitem', { name: 'Open With', exact: true });
    await trigger.focus();
    await page.keyboard.press('ArrowRight');
    const app = page.getByRole('menu', { name: 'Open With', exact: true })
        .getByRole('menuitem', { name: 'Editor <local>', exact: true });
    await expect(app).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(file).toBeFocused();
    expect(await page.evaluate(() => window.associatedLaunch)).toEqual({
        path: '/home/test/File 0.txt', appId: 'editor.desktop'
    });
    expect(await page.evaluate(() => window.opens)).toEqual([]);
});

test('Folder Open With supports associated apps and the system picker', async ({ page }) => {
    await keyboardFixture(page);
    const folder = page.getByRole('button', { name: 'Folder A', exact: true });
    const trigger = page.getByRole('menuitem', { name: 'Open With', exact: true });
    const choices = page.getByRole('menu', { name: 'Open With', exact: true });
    await folder.click({ button: 'right' });
    await trigger.click();
    await choices.getByRole('menuitem', { name: 'Editor <local>', exact: true }).click();
    expect(await page.evaluate(() => window.associatedLaunch)).toEqual({
        path: '/home/test/Folder A', appId: 'editor.desktop'
    });

    await page.evaluate(() => { window.noAssociatedApps = true; });
    await folder.press('Shift+F10');
    await trigger.focus();
    await trigger.press('ArrowRight');
    const other = choices.getByRole('menuitem', { name: 'Open With Other…', exact: true });
    await expect(other).toBeFocused();
    await other.press('Enter');
    expect(await page.evaluate(() => window.otherAppPath)).toBe('/home/test/Folder A');
    await expect(folder).toBeFocused();
});

test('Folder Open With remembers only the chosen path and can forget it', async ({ page }) => {
    await keyboardFixture(page);
    const folder = name => page.getByRole('button', { name, exact: true });
    const item = name => page.getByRole('menuitem', { name, exact: true });
    const menu = name => folder(name).click({ button: 'right' });
    const choices = page.getByRole('menu', { name: 'Open With', exact: true });
    const shortcut = item('Open in Visual Studio Code');
    await page.evaluate(() => {
        window.rememberedApp = { id: 'code.desktop', name: 'Visual Studio Code' };
    });
    await menu('Folder A');
    await item('Open With').click();
    await item('Open With Other…').click();
    await page.evaluate(() => { window.extraApps = [window.rememberedApp]; });
    await menu('Folder B');
    await item('Open With').click();
    await expect(item('Visual Studio Code')).toBeVisible();
    await expect(choices.getByRole('separator')).toHaveCount(0);
    await expect(shortcut).toHaveCount(0);
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    await menu('Folder A');
    await expect(shortcut).toHaveCount(0);
    await item('Open With').click();
    await expect(choices.getByRole('menuitem')).toHaveText([
        'Open in Visual Studio Code', 'Editor <local>', 'Open With Other…', 'Forget App for This Folder'
    ]);
    await expect(choices.locator(':scope > hr:nth-child(2)')).toBeVisible();
    await shortcut.click();
    expect(await page.evaluate(() => window.associatedLaunch)).toEqual({
        path: '/home/test/Folder A', appId: 'code.desktop'
    });
    await menu('Folder A');
    await item('Open With').click();
    await item('Forget App for This Folder').click();
    await menu('Folder A');
    await item('Open With').click();
    await expect(item('Visual Studio Code')).toBeVisible();
    await expect(shortcut).toHaveCount(0);
    await expect(choices.getByRole('separator')).toHaveCount(0);
});

test('Folder background Group By and View submenus expand on hover', async ({ page }) => {
    await keyboardFixture(page);
    await page.locator('.main').click({ button: 'right', position: { x: 5, y: 5 } });
    const menu = page.getByRole('menu', { name: 'Folder actions' });
    const group = menu.getByRole('menuitem', { name: 'Group By', exact: true });
    await group.hover();
    const groupMenu = page.getByRole('menu', { name: 'Group By', exact: true });
    await expect(groupMenu.getByRole('menuitemradio', { name: 'Type' })).toBeVisible();
    const view = menu.getByRole('menuitem', { name: 'View', exact: true });
    await view.hover();
    await expect(groupMenu).toHaveCount(0);
    const viewMenu = page.getByRole('menu', { name: 'View', exact: true });
    await expect(viewMenu.getByRole('menuitemradio', { name: 'List' })).toBeVisible();
    await view.press('ArrowRight');
    await expect(viewMenu.getByRole('menuitemradio', { checked: true })).toBeFocused();
    await page.keyboard.press('ArrowLeft');
    await expect(view).toBeFocused();
    await expect(viewMenu).toHaveCount(0);
});

test('file context menu supports keyboard focus, sort and opening a folder in a new tab', async ({ page }) => {
    await keyboardFixture(page);
    const folder = page.getByRole('button', { name: 'Folder A', exact: true });
    const menu = page.getByRole('menu', { name: 'File actions' });
    await folder.focus();
    await page.keyboard.press('Shift+F10');
    await expect(menu.getByRole('menuitem', { name: 'Open', exact: true })).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(folder).toBeFocused();
    await page.keyboard.press('Shift+F10');
    const sort = menu.getByRole('menuitem', { name: 'Sort', exact: true });
    const sortMenu = page.getByRole('menu', { name: 'Sort files' });
    await sort.hover();
    await expect(sortMenu).toBeVisible();
    await expect(menu).toBeVisible();
    await sort.focus();
    await page.keyboard.press('ArrowRight');
    await expect(sortMenu.getByRole('menuitemradio', { checked: true })).toBeFocused();
    await page.keyboard.press('ArrowLeft');
    await expect(sortMenu).toBeHidden();
    await expect(sort).toBeFocused();
    await sort.click();
    await sortMenu.getByRole('menuitemradio', { name: 'Z-A', exact: true }).click();
    await expectToolbarViewOption(page, 'Sort By', 'name:desc');
    await folder.click({ button: 'right' });
    await menu.getByRole('menuitem', { name: 'Open in New Tab', exact: true }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test/Folder A');
    await expect(page.getByRole('tab')).toHaveCount(2);
});

test('View menu toggles native full screen and returns focus to View', async ({ page }) => {
    await keyboardFixture(page);
    const view = page.locator('.titlebar .menu-item').filter({ hasText: /^View/ });
    await view.click();
    const fullscreen = page.getByRole('button', { name: 'Toggle Full Screen' });
    await fullscreen.press('Enter');
    await expect(view).toBeFocused();
    await expect(fullscreen).toBeHidden();
    expect(await page.evaluate(() => window.fullscreenToggles)).toBe(1);
});

test('View menu toggles developer tools and returns focus to View', async ({ page }) => {
    await keyboardFixture(page);
    const view = page.locator('.titlebar .menu-item').filter({ hasText: /^View/ });
    await view.click();
    const devtools = page.getByRole('button', { name: 'Toggle Developer Tools' });
    await devtools.click();
    await expect(view).toBeFocused();
    await expect(devtools).toBeHidden();
    expect(await page.evaluate(() => window.devtoolsToggles)).toBe(1);
});

test('Open in Terminal uses the current or right-clicked folder', async ({ page }) => {
    await keyboardFixture(page);
    await page.locator('.titlebar .menu-item').filter({ hasText: /^File/ }).click();
    await page.getByRole('button', { name: 'Open Terminal Here' }).press('Enter');
    const folder = page.getByRole('button', { name: 'Folder A', exact: true });
    await folder.click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Open in Terminal', exact: true }).click();
    await page.locator('.main').click({ button: 'right', position: { x: 5, y: 5 } });
    await page.getByRole('menuitem', { name: 'Open in Terminal', exact: true }).click();
    expect(await page.evaluate(() => window.terminalPaths)).toEqual([
        '/home/test', '/home/test/Folder A', '/home/test'
    ]);
    expect(await page.evaluate(() => window.listCalls)).toEqual(['/home/test']);
});

test('Disk Usage Analyzer uses the right-clicked folder or current directory', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' }));
    await keyboardFixture(page);
    const analyzer = page.getByRole('menuitem', { name: 'Disk Usage Analyzer', exact: true });
    await page.getByRole('button', { name: 'Folder A', exact: true }).click({ button: 'right' });
    await analyzer.click();
    await page.locator('.main').click({ button: 'right', position: { x: 5, y: 5 } });
    await analyzer.click();
    expect(await page.evaluate(() => window.analyzerPaths)).toEqual(['/home/test/Folder A', '/home/test']);
});

test('Windows hides Disk Usage Analyzer in folder, background, and sidebar menus', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Win32' }));
    await keyboardFixture(page);
    const analyzer = page.getByRole('menuitem', { name: 'Disk Usage Analyzer', exact: true });
    await page.getByRole('button', { name: 'Folder A', exact: true }).click({ button: 'right' });
    await expect(page.getByRole('menuitem', { name: 'Open in Terminal', exact: true })).toBeVisible();
    await expect(analyzer).toHaveCount(0);
    await page.locator('.main').click({ button: 'right', position: { x: 5, y: 5 } });
    await expect(page.getByRole('menuitem', { name: 'New Folder', exact: true })).toBeVisible();
    await expect(analyzer).toHaveCount(0);
    await page.locator('.sidebar').getByRole('button', { name: 'Home', exact: true }).click({ button: 'right' });
    await expect(page.getByRole('menuitem', { name: 'Open in New Tab', exact: true })).toBeVisible();
    await expect(analyzer).toHaveCount(0);
});

test('recursive filename search keeps results in its tab and ignores a cancelled batch', async ({ page }) => {
    await keyboardFixture(page);
    await page.keyboard.press('Control+f');
    const search = page.getByRole('searchbox', { name: 'Search filenames' });
    await expect(search).toBeFocused();
    await expect(page.locator('.tauri-workspace .tab-content-toolbar + #tauri-search-form')).toBeVisible();
    const more = page.getByRole('button', { name: 'More options' });
    const min = page.getByLabel('Minimum size (bytes)');
    const max = page.getByLabel('Maximum size (bytes)');
    await expect(min).toBeHidden();
    await more.click();
    await expect(page.getByLabel('Max Search Depth')).toHaveValue('1');
    await page.getByLabel('Max Search Depth').fill('2');
    await min.fill('20');
    await max.fill('4');
    await search.fill('report');
    await search.press('Enter');
    await expect(page.getByText('Minimum size cannot be greater than maximum size.')).toBeVisible();
    expect(await page.evaluate(() => window.searchArgs)).toBeUndefined();
    await max.fill('80');
    const from = '2026-11-01T08:00';
    await page.getByLabel('Modified from').fill(from);
    await search.press('Enter');
    const report = page.getByRole('button', { name: 'Report.txt', exact: true });
    await expect(report).toBeVisible();
    expect(await page.evaluate(() => window.searchArgs)).toEqual({
        path: '/home/test', query: 'report', showHidden: true,
        options: {
            minSize: 20, maxSize: 80, folderDepth: 2, modifiedTo: null,
            modifiedFrom: await page.evaluate(value => new Date(value).getTime() / 1000, from)
        }
    });
    await page.keyboard.press('Control+t');
    await expect(report).toHaveCount(0);
    await expect(search).toBeHidden();
    await page.keyboard.press('Control+Tab');
    await expect(report).toBeVisible();
    await expect(min).toHaveValue('20');
    await expect(page.getByRole('button', { name: 'Fewer options' })).toBeVisible();
    await page.getByRole('button', { name: 'Stop', exact: true }).click();
    expect(await page.evaluate(() => window.cancelledSearch)).toBe('search-1');
    await page.evaluate(() => window.finishSearch({
        entries: [{ name: 'Late.txt', path: '/home/test/Late.txt' }], skipped: 0, done: true, limited: false
    }));
    await expect(page.getByRole('button', { name: 'Late.txt', exact: true })).toHaveCount(0);
    await expect(report).toBeVisible();
    await page.getByRole('button', { name: 'Close Search' }).click();
    await expect(page.getByRole('button', { name: 'File 0.txt', exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.listCalls)).toEqual(['/home/test', '/home/test']);
});

test('New Document opens templates and creates a document ready for inline rename', async ({ page }) => {
    await keyboardFixture(page);
    const background = page.locator('.main');
    await background.click({ button: 'right', position: { x: 6, y: 6 } });
    await page.getByRole('menuitem', { name: 'New Document', exact: true }).click();
    const submenu = page.getByRole('menu', { name: 'New Document', exact: true });
    await expect(submenu.getByRole('menuitem', { name: 'Open Templates Folder' })).toBeVisible();
    await submenu.getByRole('menuitem', { name: 'Letter', exact: true }).click();
    const rename = page.getByRole('textbox', { name: 'Name', exact: true });
    await expect(rename).toBeFocused();
    await expect(rename).toHaveValue('Letter (Copy 1).txt');
    expect(await page.evaluate(() => window.documentRequest)).toEqual({ parent: '/home/test', name: 'Letter.txt' });
    expect(await page.evaluate(() => window.listCalls)).toEqual(['/home/test']);
    await page.keyboard.press('Escape');
    await background.click({ button: 'right', position: { x: 6, y: 6 } });
    await page.getByRole('menuitem', { name: 'New Document', exact: true }).click();
    await submenu.getByRole('menuitem', { name: 'Open Templates Folder' }).click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test/Templates');
});

test('Workspace adds shortcuts, reorders them, and keeps sources in place', async ({ page }) => {
    await keyboardFixture(page);
    const section = page.locator('.tauri-workspace-shortcuts');
    const folder = page.getByRole('button', { name: 'Folder A', exact: true });
    await folder.click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Add to Workspace', exact: true }).click();
    const shortcut = name => section.getByRole('button', { name, exact: true });
    await expect(shortcut('Folder A')).toBeVisible();
    const file = page.locator('.main').getByRole('button', { name: 'File 0.txt', exact: true });
    await dragFileTo(page, file, shortcut('Workspace'));
    await expect(page.locator('.tauri-file-drag-ghost')).toHaveText('Add File 0.txt');
    await page.mouse.up();
    await expect(shortcut('File 0.txt')).toBeVisible();
    await expect(shortcut('File 0.txt').locator('.tauri-entry-icon')).toBeVisible();
    await expect(file).toBeVisible();
    expect(await page.evaluate(() => window.copiedSources)).toEqual([]);
    await shortcut('Folder A').dragTo(shortcut('File 0.txt'));
    await expect(section.locator('.tauri-workspace-place')).toHaveText(['Folder A', 'File 0.txt']);
    await page.reload();
    await expect(section.locator('.tauri-workspace-place')).toHaveText(['Folder A', 'File 0.txt']);
    await shortcut('File 0.txt').click();
    expect(await page.evaluate(() => window.opens)).toEqual(['/home/test/File 0.txt']);
    await page.keyboard.press('Control+b');
    await expect(shortcut('Folder A').locator('.tauri-place-label')).toBeHidden();
    await shortcut('Folder A').hover();
    await expect(shortcut('Folder A')).not.toBeFocused();
    await page.keyboard.press('F2');
    const label = section.getByRole('textbox', { name: 'Workspace name' });
    await expect(label).toBeFocused();
    await expect(shortcut('File 0.txt').locator('.tauri-place-label')).toBeVisible();
    await expect(label.locator('..').locator('.tauri-entry-icon')).toHaveAttribute('src', 'icons/folder.svg');
    await label.fill('Project');
    await label.press('Enter');
    const projectIcon = shortcut('Project').locator('.tauri-entry-icon');
    const previouslyRenderedIcon = await projectIcon.elementHandle();
    await shortcut('Project').click();
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('/home/test/Folder A');
    await expect(shortcut('Project')).toHaveAttribute('aria-current', 'page');
    expect(await projectIcon.evaluate((icon, previous) => icon === previous, previouslyRenderedIcon)).toBe(true);
    await shortcut('Project').click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Remove From Workspace', exact: true }).click();
    await expect(shortcut('Project')).toHaveCount(0);
    await page.reload();
    await expect(section.locator('.tauri-workspace-place')).toHaveCount(1);
    await expect(shortcut('File 0.txt').locator('.tauri-place-label')).toBeHidden();
});

test('folder background and sidebar locations expose their context actions', async ({ page }) => {
    await keyboardFixture(page);
    const main = page.locator('.main');
    const folderMenu = page.getByRole('menu', { name: 'Folder actions' });
    await main.click({ button: 'right', position: { x: 5, y: 5 } });
    await expect(folderMenu.getByRole('menuitem', { name: 'New Folder', exact: true })).toBeEnabled();
    await expect(folderMenu.getByRole('menuitem', { name: 'New Document', exact: true })).toBeEnabled();
    await expect(folderMenu.getByRole('menuitem', { name: 'Paste', exact: true })).toBeDisabled();
    await folderMenu.getByRole('menuitem', { name: 'View', exact: true }).click();
    await page.getByRole('menu', { name: 'View', exact: true }).getByRole('menuitemradio', { name: 'List' }).click();
    await expect(main.locator('.tauri-list-header')).toBeVisible();

    const root = page.locator('.sidebar').getByRole('button', { name: 'File System', exact: true });
    await root.hover();
    await root.focus();
    await page.keyboard.press('Shift+F10');
    const locationMenu = page.getByRole('menu', { name: 'Location actions' });
    await expect(locationMenu.getByRole('menuitem', { name: 'Open in New Window' })).toBeEnabled();
    await locationMenu.getByRole('menuitem', { name: 'Open in New Tab' }).click();
    await expect(page.getByRole('tab')).toHaveCount(2);
    await expect(page.getByRole('tab', { selected: true })).toHaveAccessibleName('File System');
});

test('refresh rereads the folder and clears the filter', async ({ page }) => {
    await keyboardFixture(page);
    const filter = page.getByRole('textbox', { name: 'Filter files' });
    await filter.fill('File 1');
    await expect(page.locator('.tauri-entry-name')).toHaveText('File 1.txt');
    await page.keyboard.press('Control+r');
    await expect(filter).toHaveText('');
    await expect(page.locator('.tauri-entry')).toHaveCount(10);
    await page.keyboard.press('F5');
    await expect(filter).toHaveText('');
    expect(await page.evaluate(() => window.listCalls)).toEqual(Array(3).fill('/home/test'));
});

test('Ctrl+wheel changes only the current view icon size and persists it', async ({ page }) => {
    await keyboardFixture(page);
    const main = page.locator('.main');
    const icon = main.locator('.tauri-entry-icon').first();
    await expect(icon).toHaveCSS('width', '48px');
    const wheel = ctrlKey => main.evaluate((pane, ctrlKey) =>
        pane.dispatchEvent(new WheelEvent('wheel', { ctrlKey, deltaY: -100, cancelable: true })), ctrlKey);
    expect(await wheel(false)).toBe(true);
    await expect(icon).toHaveCSS('width', '48px');
    expect(await wheel(true)).toBe(true);
    await expect(icon).toHaveCSS('width', '64px');
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await expect(icon).toHaveCSS('width', '24px');
    await main.dispatchEvent('wheel', { ctrlKey: true, deltaY: 100, cancelable: true });
    await expect(icon).toHaveCSS('width', '16px');
    await page.reload();
    await expect(icon).toHaveCSS('width', '16px');
    await page.getByRole('button', { name: 'Grid View', exact: true }).click();
    await expect(icon).toHaveCSS('width', '64px');
});

test('grouped listings use one file tab stop and select all in the filtered view', async ({ page }) => {
    await keyboardFixture(page);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    const cards = page.locator('.tauri-entry');
    const tabStop = page.locator('.tauri-entry[tabindex="0"]');
    await expect(tabStop).toHaveCount(1);
    await expect(cards.first()).toHaveAttribute('tabindex', '0');
    await cards.first().focus();
    await page.keyboard.press('End');
    await expect(cards.last()).toBeFocused();
    await expect(tabStop).toHaveCount(1);
    await expect(cards.last()).toHaveAttribute('tabindex', '0');
    await page.keyboard.press('Shift+Tab');
    await expect(cards.last()).not.toBeFocused();
    await page.keyboard.press('Tab');
    await expect(cards.last()).toBeFocused();

    await page.getByRole('textbox', { name: 'Filter files' }).fill('File 1');
    await expect(cards).toHaveCount(1);
    await expect(tabStop).toHaveAccessibleName('File 1.txt');
    await tabStop.focus();
    await page.keyboard.press('Control+a');
    await expect(page.locator('.highlight_select .tauri-entry-name')).toHaveText('File 1.txt');
});

test('Help shortcut reference traps focus, blocks file shortcuts and restores the menu', async ({ page }) => {
    await keyboardFixture(page);
    const help = page.locator('.menu-item').filter({ has: page.locator('[data-action="keyboard-shortcuts"]') });
    await help.focus();
    await page.keyboard.press('Enter');
    const trigger = page.getByRole('button', { name: 'Keyboard Shortcuts', exact: true });
    await trigger.focus();
    await page.keyboard.press('Enter');
    const dialog = page.getByRole('dialog', { name: 'Keyboard Shortcuts' });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole('button', { name: 'Close', exact: true })).toBeFocused();
    const before = await page.locator('.tauri-tab').count();
    await page.keyboard.press('Control+t');
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Shift+Delete');
    await page.keyboard.press('F5');
    await expect(page.locator('.tauri-tab')).toHaveCount(before);
    await expect(page.locator('.highlight_select')).toHaveCount(0);
    expect(await page.evaluate(() => window.listCalls)).toEqual(['/home/test']);
    await expect(page.locator('.tauri-delete-dialog')).not.toBeVisible();
    for (let i = 0; i < 4; i++) {
        await page.keyboard.press('Tab');
        expect(await dialog.evaluate(el => el.contains(document.activeElement))).toBe(true);
    }
    await page.keyboard.press('Shift+Tab');
    expect(await dialog.evaluate(el => el.contains(document.activeElement))).toBe(true);
    await page.keyboard.press('Escape');
    await expect(dialog).not.toBeVisible();
    await expect(help).toBeFocused();
    await help.click();
    await trigger.click();
    await dialog.getByRole('button', { name: 'Close', exact: true }).click();
    await expect(help).toBeFocused();
});

test('About uses Tauri package data literally and handles unavailable version info', async ({ page }) => {
    await page.addInitScript(() => {
        window.homepageOpens = 0;
        window.__TAURI__ = { core: { invoke: async command => {
            if (command === 'open_project_homepage') {
                window.homepageOpens++;
                if (window.failHomepage) throw new Error('browser unavailable');
                return null;
            }
            if (command === 'app_info') {
                if (window.failAppInfo) throw new Error('unavailable');
                return { name: '<App>', version: '2.3.0', description: '<Tauri conversion>' };
            }
            if (command === 'home_directory') return '/home/test';
            if (command === 'user_places') return [];
            if (command === 'filesystem_root') return '/';
            if (command === 'list_directory') return { entries: [], failures: [] };
            return false;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const help = page.locator('.menu-item').filter({ has: page.locator('[data-action="about"]') });
    await help.click();
    await page.getByRole('button', { name: 'About', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'About', exact: true });
    await expect(dialog).toBeVisible();
    await expect(dialog.locator('#about-app-name')).toHaveText('<App>');
    await expect(dialog.locator('#about-app-description')).toHaveText('<Tauri conversion>');
    await expect(dialog.locator('#about-app-version')).toHaveText('Version 2.3.0');
    await expect(dialog).toContainText('Powered by Tauri');
    const homepage = dialog.getByRole('link', { name: 'Project Homepage' });
    await page.keyboard.press('Tab');
    await expect(homepage).toBeFocused();
    await expect(homepage).toHaveAttribute('href', 'https://github.com/stxlogic/sfm');
    await page.keyboard.press('Enter');
    await expect.poll(() => page.evaluate(() => window.homepageOpens)).toBe(1);
    await page.evaluate(() => { window.failHomepage = true; });
    await homepage.click();
    await expect(dialog.getByRole('status')).toContainText('browser unavailable');
    await expect(dialog).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(help).toBeFocused();
    await page.evaluate(() => { window.failAppInfo = true; });
    await help.click();
    await page.getByRole('button', { name: 'About', exact: true }).click();
    await expect(dialog.locator('#about-app-version')).toHaveText('Version information unavailable');
    await dialog.getByRole('button', { name: 'Close', exact: true }).click();
    await expect(dialog).not.toBeVisible();
});

const previewPng = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAIAAAABACAYAAADS1n9/AAAAuUlEQVR4nO3SMQHAIADAsDErmEQxNkAGRxMFPTrm2ucj638dwFsGiDNAnAHiDBBngDgDxBkgzgBxBogzQJwB4gwQZ4A4A8QZIM4AcQaIM0CcAeIMEGeAOAPEGSDOAHEGiDNAnAHiDBBngDgDxBkgzgBxBogzQJwB4gwQZ4A4A8QZIM4AcQaIM0CcAeIMEGeAOAPEGSDOAHEGiDNAnAHiDBBngDgDxBkgzgBxBogzQJwB4gwQZ4A4A8RdPS4DAM85UKMAAAAASUVORK5CYII=';

async function previewFixture(page, { count = 0, delayed = false, video = false } = {}) {
    const svg = 'data:image/svg+xml;base64,' + Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40" onload="window.svgExecuted=true"><rect width="80" height="40" fill="orange"/><script>window.svgExecuted=true</script><image href="https://preview-invalid.example/leak"/></svg>`).toString('base64');
    await page.addInitScript(({ png, svg, count, delayed, video }) => {
        window.previewCalls = []; window.previewPending = []; window.previewCancelled = []; window.previewBusy = 0; window.previewPeak = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries: args.path !== '/home/test' ? [] : count ?
                Array.from({ length: count }, (_, i) => ({ name: `Image ${i}.png`, path: `/home/test/Image ${i}.png`, contentType: 'image/png', size: 200, mtime: 1 })) : [
                    { name: 'Folder', path: '/home/test/Folder', isDirectory: true },
                    { name: 'Photo # <red>.png', path: '/home/test/Photo # <red>.png', contentType: 'image/png', isSymlink: true, isWritable: false },
                    { name: 'Vector.svg', path: '/home/test/Vector.svg', contentType: 'image/svg+xml' },
                    { name: 'Broken.png', path: '/home/test/Broken.png', contentType: 'image/png' },
                    { name: 'Huge.png', path: '/home/test/Huge.png', contentType: 'image/png' },
                    { name: 'Text.txt', path: '/home/test/Text.txt', contentType: 'text/plain' },
                    ...(video ? [
                        { name: 'Clip # <one>.mp4', path: '/home/test/Clip # <one>.mp4', contentType: 'video/mp4' },
                        { name: 'Broken.mkv', path: '/home/test/Broken.mkv', contentType: 'video/x-matroska' }
                    ] : [])
                ], failures: [] };
            if (command === 'system_file_icon' && video && args.contentType === 'video/mp4') {
                return new Promise(resolve => { window.finishVideoIcon = () => resolve(png); });
            }
            if (command === 'cancel_image_preview') {
                window.previewCancelled.push(args.id);
                window.previewPending.find(resolve => resolve.id === args.id)?.();
                return;
            }
            if (command === 'image_preview') {
                window.previewCalls.push(args.path);
                window.previewPeak = Math.max(window.previewPeak, ++window.previewBusy);
                if (delayed) await new Promise(resolve => {
                    resolve.id = args.id;
                    window.previewPending.push(resolve);
                });
                window.previewBusy--;
                if (args.path.endsWith('Broken.mkv')) return null;
                if (args.path.endsWith('Vector.svg')) return svg;
                if (args.path.endsWith('Broken.png')) return 'data:image/png;base64,Y29ycnVwdA==';
                if (args.path.endsWith('Huge.png')) return 'https://preview-invalid.example/not-a-data-url.png';
                return png;
            }
            return null;
        } } };
    }, { png: previewPng, svg, count, delayed, video });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    if (count > 1000) await expect(page.locator('.tauri-entry').first()).toBeVisible();
    else await expect(page.locator('.tauri-entry')).toHaveCount(count || (video ? 8 : 6));
}

test('provider video URLs keep video icons and emblems without requesting thumbnails', async ({ page }) => {
    await keyboardFixture(page);
    await page.keyboard.press('Control+l');
    const location = page.getByRole('combobox', { name: 'Location', exact: true });
    await location.fill('dav://server/videos');
    await location.press('Enter');
    const movie = page.locator('.tauri-entry').filter({ hasText: 'Movie.MP4' });
    await movie.click();
    for (const mode of ['List View', 'Grid View']) {
        await page.getByRole('button', { name: mode, exact: true }).click();
        await expect(page.locator('.tauri-entry .bi-file-earmark-play')).toHaveCount(6);
        await expect(movie.locator('.tauri-icon-emblem')).toHaveCount(2);
        await expect(movie).toHaveAttribute('aria-pressed', 'true');
        await expect(page.locator('.tauri-entry .bi-file-earmark-text')).toHaveCount(1);
        expect(await movie.locator('.tauri-icon-wrap').evaluate(node => previewTargets.has(node))).toBe(false);
    }
    expect(await page.evaluate(() => (window.videoRequests || []).filter(path => path.startsWith('dav://')))).toEqual([]);
});

test('video thumbnails share grid and list previews and keep the fallback for invalid videos', async ({ page }) => {
    await previewFixture(page, { video: true });
    const clip = page.getByRole('button', { name: 'Clip # <one>.mp4', exact: true });
    const broken = page.getByRole('button', { name: 'Broken.mkv', exact: true });
    await expect(clip.locator('.tauri-image-preview')).toBeVisible();
    await expect(broken.locator('.bi-file-earmark-play')).toBeVisible();
    await expect.poll(() => page.evaluate(() => typeof window.finishVideoIcon)).toBe('function');
    await page.evaluate(() => window.finishVideoIcon());
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await expect(clip.locator('.tauri-image-preview')).toBeVisible();
    await expect(broken.locator('.bi-file-earmark-play')).toBeVisible();
    expect(await page.evaluate(() => window.previewCalls.filter(path => path.endsWith('.mp4')))).toEqual([
        '/home/test/Clip # <one>.mp4'
    ]);
});

test('image and SVG previews survive grid/list/group/filter with literal paths and safe fallbacks', async ({ page }) => {
    const external = [];
    page.on('request', request => { if (request.url().startsWith('https://preview-invalid.example')) external.push(request.url()); });
    await previewFixture(page);
    await expect(page.locator('.tauri-image-preview')).toHaveCount(2);
    const photo = page.locator('.tauri-entry').filter({ hasText: 'Photo # <red>.png' });
    await expect(photo.locator('.tauri-icon-emblem')).toHaveCount(2);
    expect(await page.evaluate(() => window.svgExecuted)).toBeUndefined();
    expect(external).toEqual([]);
    for (const name of ['Broken.png', 'Huge.png']) {
        await expect(page.locator('.tauri-entry').filter({ hasText: name }).locator('img')).toHaveAttribute('src', 'icons/image-generic.svg');
    }
    await photo.click();
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    await expect(page.locator('.tauri-image-preview')).toHaveCount(2);
    await expect(page.locator('.highlight_select')).toHaveCount(1);
    await chooseToolbarViewOption(page, 'Group By', 'Type');
    await expect(page.locator('.tauri-image-preview')).toHaveCount(2);
    await page.getByRole('textbox', { name: 'Filter files' }).fill('Vector');
    await expect(page.locator('.tauri-image-preview')).toHaveCount(1);
    expect(await page.evaluate(() => window.previewCalls.length)).toBe(4);
    await page.getByRole('textbox', { name: 'Filter files' }).fill('');
    await page.locator('.main').focus();
    await page.keyboard.press('F5');
    await expect.poll(() => page.evaluate(() => window.previewCalls.length)).toBe(8);
    expect(external).toEqual([]);
});

test('preview requests stay bounded, skip offscreen files and ignore replies after navigation', async ({ page }) => {
    await page.setViewportSize({ width: 760, height: 520 });
    await previewFixture(page, { count: 200, delayed: true });
    await expect.poll(() => page.evaluate(() => window.previewCalls.length)).toBe(4);
    expect(await page.evaluate(() => window.previewPeak)).toBe(4);
    await page.getByRole('button', { name: 'List View', exact: true }).click();
    expect(await page.evaluate(() => window.previewCalls.length)).toBe(4);
    // Navigate while both visible and queued previews still belong to the old view.
    await page.keyboard.press('Control+l');
    await page.locator('.location').fill('/home/test/elsewhere');
    await page.locator('.location').press('Enter');
    await expect(page.locator('.tauri-entry')).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => window.previewCancelled.length)).toBe(4);
    await expect.poll(() => page.evaluate(() => previewActive)).toBe(0);
    expect(await page.evaluate(() => [previewRequests.size, previewQueue.length, previewCacheBytes])).toEqual([0, 0, 0]);
    await expect(page.locator('.tauri-image-preview')).toHaveCount(0);
    expect(await page.evaluate(() => window.previewCalls.length)).toBe(4);
    expect(await page.evaluate(() => previewCacheBytes)).toBeLessThanOrEqual(12 * 1024 * 1024);
    expect(await page.evaluate(() => previewCache.size)).toBeLessThanOrEqual(128);
});

test('virtual grid and list retain usable image fallbacks and emblems after failed previews', async ({ page }) => {
    const external = [];
    await page.route('https://preview-invalid.example/**', route => {
        external.push(route.request().url());
        return route.abort();
    });
    await page.addInitScript(png => {
        const names = ['A.png', 'B.tif', 'C.svg', 'D.png', 'E.png', 'F.svg', 'G.svg'];
        const entries = Array.from({ length: 1500 }, (_, i) => {
            const name = names[i] || `Other-${i}.txt`;
            return { name, path: '/home/test/' + name, contentType: names[i] ? 'image/' + name.split('.')[1] : 'text/plain',
                isWritable: i !== 0, isSymlink: i === 0 };
        });
        window.__TAURI__ = { core: { invoke: async (command, args) => {
            if (command === 'home_directory') return '/home/test';
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return { entries, failures: [] };
            if (command === 'image_preview') {
                if (args.path.endsWith('A.png')) return 'data:image/png;base64,Y29ycnVwdA==';
                if (args.path.endsWith('C.svg')) return 'data:image/svg+xml;base64,' + btoa('<svg>');
                if (args.path.endsWith('D.png')) return 'data:image/png;base64,' + 'A'.repeat(1500000);
                if (args.path.endsWith('E.png')) return png;
                if (args.path.endsWith('F.svg')) {
                    const drawing = `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">
                        <script>window.svgExecuted=true</script><image href="https://preview-invalid.example/leak"/>
                        ${'<rect width="64" height="32" fill="blue"/>'.repeat(512)}</svg>`;
                    return 'data:image/svg+xml;base64,' + btoa(drawing);
                }
                if (args.path.endsWith('G.svg')) return 'data:image/svg+xml;base64,' + 'A'.repeat(1500000);
            }
            return null;
        } } };
    }, previewPng);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const card = name => page.locator(`.tauri-virtual-rows [data-path="/home/test/${name}"]`);
    await card('A.png').click();
    for (const mode of ['List View', 'Grid View']) {
        await page.getByRole('button', { name: mode, exact: true }).click();
        const vector = card('F.svg').locator('img.tauri-image-preview');
        await expect(vector).toBeVisible();
        await expect.poll(() => vector.evaluate(img => img.naturalWidth)).toBe(64);
        await expect(card('E.png').locator('.tauri-image-preview')).toBeVisible();
        await expect.poll(() => page.evaluate(() => previewRequests.size)).toBe(0);
        for (const name of ['A.png', 'B.tif', 'C.svg', 'D.png', 'G.svg']) {
            await expect(card(name).locator('.tauri-entry-icon')).toHaveAttribute('src', 'icons/image-generic.svg');
        }
        await expect(card('A.png').locator('.tauri-icon-emblem')).toHaveCount(2);
        await expect(card('A.png')).toHaveAttribute('aria-pressed', 'true');
    }
    expect(await page.evaluate(() => window.svgExecuted)).toBeUndefined();
    expect(external).toEqual([]);
});

test('virtual preview work follows rapid scrolling without painting obsolete replies', async ({ page }) => {
    await page.setViewportSize({ width: 760, height: 520 });
    await previewFixture(page, { count: 5000, delayed: true });
    await expect.poll(() => page.evaluate(() => window.previewBusy)).toBe(4);
    for (const fraction of [1, 0.25, 0.75, 0.5, 0]) {
        const calls = await page.evaluate(() => window.previewCalls.length);
        await page.locator('.main').evaluate((node, end) => { node.scrollTop = end * node.scrollHeight; }, fraction);
        await expect.poll(() => page.evaluate(() => window.previewCalls.length)).toBeGreaterThan(calls);
        expect(await page.evaluate(() => previewQueue.length)).toBeLessThanOrEqual(128);
        expect(await page.evaluate(() => previewRequests.size)).toBeLessThanOrEqual(132);
        await expect(page.locator('.tauri-image-preview')).toHaveCount(0);
    }
    expect(await page.evaluate(() => window.previewPeak)).toBe(4);
    await page.evaluate(() => window.previewPending.splice(0).forEach(resolve => resolve()));
    await expect(page.locator('.tauri-image-preview').first()).toBeVisible();
    expect(await page.evaluate(() => previewCacheBytes)).toBeLessThanOrEqual(12 * 1024 * 1024);
});

test('archive actions select formats, preserve unrelated actions, and patch the listing', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Linux x86_64' }));
    await page.addInitScript(() => {
        const directory = '/home/test';
        window.archiveCalls = [];
        window.listCalls = 0;
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return directory;
            if (command === 'filesystem_root') return '/';
            if (command === 'user_places') return [];
            if (command === 'copy_supported' || command === 'recent_supported') return true;
            if (command === 'list_recent') return {
                entries: [{ name: 'notes.zip', path: '/other/notes.zip' }, { name: 'extra.txt', path: '/elsewhere/extra.txt' }], failures: []
            };
            if (command === 'delete_supported') return true;
            if (command === 'list_directory') {
                window.listCalls++;
                return { entries: [
                    { name: 'notes.txt', path: directory + '/notes.txt' },
                    { name: 'report.txt', path: directory + '/report.txt' },
                    { name: 'notes.zip', path: directory + '/notes.zip' }
                ], failures: [] };
            }
            if (command === 'start_copy') {
                window.archiveCalls.push({ mode: args.archive, sources: args.sources });
                window.archiveDestination = args.destination;
                const result = { cancelled: false, completed: [], conflicts: [], failures: [], recovery: [] };
                if (args.archive === 'compress' && !args.overwrites.length) {
                    result.conflicts.push({ source: args.sources[0], destination: directory + '/notes.zip', expected: 'old-zip' });
                    args.progress.onmessage({ phase: 'finished', result });
                } else {
                    const name = { compress: 'notes.zip', 'compress-tar-gz': 'notes.tar.gz', extract: 'notes' }[args.archive];
                    const path = args.destination + '/' + name;
                    args.progress.onmessage({ phase: 'copying', bytes: 512, totalBytes: 1024, count: 1 });
                    window.finalizeArchive = () => args.progress.onmessage({ phase: 'finalizing', smb: true });
                    window.finishArchive = () => {
                        result.completed.push(path);
                        args.progress.onmessage({
                            phase: 'finished', result, entryFailures: [],
                            entries: [{ name, path, isDirectory: args.archive === 'extract', mtime: Date.now() / 1000 }]
                        });
                    };
                }
                return '90';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const entry = name => page.locator('.tauri-entry').filter({ hasText: name });
    await entry('notes.txt').click();
    await entry('report.txt').click({ modifiers: ['Control'] });
    await expect(page.getByRole('button', { name: 'Extract', exact: true }).filter({ visible: true })).toBeDisabled();
    await page.getByRole('button', { name: 'Compress', exact: true }).click();
    await page.getByRole('dialog', { name: 'Compress conflict' }).getByRole('button', { name: 'Overwrite', exact: true }).click();
    await expect(page.getByRole('progressbar', { name: 'File operation progress' })).toHaveJSProperty('value', 512);
    expect(await page.evaluate(() => window.archiveCalls)).toEqual([
        { mode: 'compress', sources: ['/home/test/notes.txt', '/home/test/report.txt'] },
        { mode: 'compress', sources: ['/home/test/notes.txt', '/home/test/report.txt'] }
    ]);
    await page.evaluate(() => window.finalizeArchive());
    await expect(page.locator('#tauri-progress-status')).toHaveText('Finalizing on SMB…');
    await page.evaluate(() => window.finishArchive());
    await expect(page.getByText('Compressed 2 items into “notes.zip”', { exact: true })).toBeVisible();
    await expect(entry('notes.zip')).toHaveCount(1);
    await entry('notes.zip').click();
    await entry('notes.txt').click({ button: 'right' });
    const compress = page.getByRole('menuitem', { name: 'Compress', exact: true });
    const formats = page.getByRole('menu', { name: 'Compress', exact: true });
    await compress.hover();
    await expect(formats.getByRole('menuitem')).toHaveText(['tar.gz', 'tar.xz', 'zip']);
    await expect(page.getByRole('menu', { name: 'File actions' })).toBeVisible();
    await compress.focus();
    await page.keyboard.press('ArrowRight');
    await expect(formats.getByRole('menuitem', { name: 'tar.gz' })).toBeFocused();
    await page.keyboard.press('ArrowLeft');
    await expect(formats).toBeHidden();
    await expect(compress).toBeFocused();
    await compress.click();
    await formats.getByRole('menuitem', { name: 'tar.gz' }).click();
    await expect.poll(() => page.evaluate(() => window.archiveCalls.at(-1).mode)).toBe('compress-tar-gz');
    await entry('report.txt').click();
    await expect(page.locator('.tauri-trash').filter({ visible: true })).toBeEnabled();
    await page.evaluate(() => window.finishArchive());
    await expect(entry('notes.tar.gz')).toHaveCount(1);
    await chooseToolbarViewOption(page, 'Group By', 'Date Modified');
    await entry('notes.tar.gz').click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Extract', exact: true }).click();
    await page.evaluate(() => window.finishArchive());
    await expect(page.getByText('Extracted “notes.tar.gz” to “notes”', { exact: true })).toBeVisible();
    const today = page.locator('.tauri-group').filter({ has: page.getByRole('heading', { name: 'Today', exact: true }) });
    await expect(today.getByRole('button', { name: 'notes', exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.listCalls)).toBe(1);
    await page.getByRole('button', { name: 'Recent', exact: true }).click();
    await page.getByRole('button', { name: 'notes.zip', exact: true }).click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Extract', exact: true }).click();
    await expect.poll(() => page.evaluate(() => window.archiveDestination)).toBe('/other');
    await page.evaluate(() => window.finishArchive());
    await expect(today.getByRole('button', { name: 'notes', exact: true })).toBeVisible();
    const recentArchive = page.getByRole('button', { name: 'notes.zip', exact: true });
    await recentArchive.click({ button: 'right' });
    await compress.click();
    await formats.getByRole('menuitem', { name: 'tar.gz' }).click();
    await expect.poll(() => page.evaluate(() => window.archiveCalls.at(-1).mode)).toBe('compress-tar-gz');
    expect(await page.evaluate(() => window.archiveDestination)).toBe('/other');
    await page.evaluate(() => window.finishArchive());
    await expect(today.getByRole('button', { name: 'notes.tar.gz', exact: true })).toBeVisible();

    await page.getByRole('button', { name: 'extra.txt', exact: true }).click({ modifiers: ['Control'] });
    const openCompression = async () => {
        await recentArchive.click({ button: 'right' });
        await compress.click();
        await formats.getByRole('menuitem', { name: 'tar.gz' }).click();
    };
    const callsBeforePrompt = await page.evaluate(() => window.archiveCalls.length);
    await openCompression();
    const destination = page.getByRole('dialog', { name: 'Choose archive destination' });
    await destination.getByRole('button', { name: 'Cancel' }).click();
    expect(await page.evaluate(() => window.archiveCalls.length)).toBe(callsBeforePrompt);
    await openCompression();
    await destination.getByRole('textbox', { name: 'Destination folder' }).fill('/output');
    await destination.getByRole('textbox', { name: 'Destination folder' }).press('Enter');
    await expect.poll(() => page.evaluate(() => window.archiveDestination)).toBe('/output');
    await page.evaluate(() => window.finishArchive());
    await expect(today.locator('[data-path="/output/notes.tar.gz"]')).toBeVisible();
});

test('Windows ZIP compression and extraction use a connected SMB share', async ({ page }) => {
    await page.addInitScript(() => {
        const directory = '\\\\server-pi3\\Projects';
        const source = directory + '\\Reports';
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return directory;
            if (command === 'filesystem_root') return 'C:\\';
            if (command === 'user_places') return [];
            if (command === 'copy_supported' || command === 'delete_supported') return true;
            if (command === 'zip_compression_supported') return true;
            if (command === 'list_directory') return {
                entries: [{ name: 'Reports', path: source, isDirectory: true }], failures: []
            };
            if (command === 'start_copy') {
                window.zipRequest = { archive: args.archive, sources: args.sources, destination: args.destination };
                const extracting = args.archive === 'extract';
                const name = extracting ? 'Extracted' : 'Reports.zip';
                const path = directory + '\\' + name;
                args.progress.onmessage({
                    phase: 'finished', entryFailures: [],
                    result: { completed: [path], conflicts: [], failures: [], cancelled: false },
                    entries: [{ name, path, isDirectory: extracting }]
                });
                return '90';
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const folder = page.locator('.tauri-entry').filter({ hasText: 'Reports' });
    await folder.click();
    await expect(page.getByRole('button', { name: 'Copy', exact: true })).toBeEnabled();
    await expect(page.getByRole('button', { name: 'Extract', exact: true }).filter({ visible: true })).toBeDisabled();
    await folder.click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Compress', exact: true }).hover();
    const formats = page.getByRole('menu', { name: 'Compress', exact: true });
    await expect(formats.getByRole('menuitem')).toHaveText(['tar.gz', 'tar.xz', 'zip']);
    await formats.getByRole('menuitem', { name: 'zip', exact: true }).click();
    await expect(page.getByText('Compressed “Reports” into “Reports.zip”', { exact: true })).toBeVisible();
    await expect(page.locator('.tauri-entry').filter({ hasText: 'Reports.zip' })).toHaveCount(1);
    expect(await page.evaluate(() => window.zipRequest)).toEqual({
        archive: 'compress', sources: ['\\\\server-pi3\\Projects\\Reports'], destination: '\\\\server-pi3\\Projects'
    });
    await page.locator('.tauri-entry').filter({ hasText: 'Reports.zip' }).click();
    await page.getByRole('button', { name: 'Extract', exact: true }).filter({ visible: true }).click();
    await expect(page.locator('.tauri-entry').filter({ hasText: 'Extracted' })).toHaveCount(1);
    expect(await page.evaluate(() => window.zipRequest)).toEqual({
        archive: 'extract', sources: ['\\\\server-pi3\\Projects\\Reports.zip'], destination: '\\\\server-pi3\\Projects'
    });
});

test('Windows Shell icons are cached by extension and used in grid and list', async ({ page }) => {
    const png = require('node:fs').readFileSync(path.resolve(__dirname, '../frontend/renderer/icons/file.png'));
    const icon = 'data:image/png;base64,' + png.toString('base64');
    await page.addInitScript(icon => {
        const directory = 'C:\\Users\\Test';
        window.iconCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return directory;
            if (command === 'filesystem_root') return 'C:\\';
            if (command === 'user_places') return [];
            if (command === 'list_directory') return {
                entries: [
                    { name: 'Alpha.TXT', isSymlink: !window.updatedIcon, isWritable: !!window.updatedIcon }, { name: 'Beta.txt' }, { name: 'Gamma.log' },
                    { name: 'Folder', isDirectory: true }, { name: 'Unknown.custom' }
                ].map(entry => ({ ...entry, path: directory + '\\' + entry.name })), failures: []
            };
            if (command === 'system_file_icon') {
                window.iconCalls.push(args);
                return args.extension === 'custom' ? null : (window.updatedIcon || icon);
            }
            throw new Error(`Unexpected command: ${command}`);
        } } };
    }, icon);
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const fileIcon = name => page.locator('.tauri-entry').filter({ hasText: name }).locator('.tauri-entry-icon');
    for (const name of ['Alpha.TXT', 'Beta.txt', 'Gamma.log', 'Folder']) {
        await expect(fileIcon(name)).toHaveAttribute('src', icon);
    }
    await expect(fileIcon('Unknown.custom')).toHaveAttribute('src', 'icons/file.png');
    await expect.poll(() => page.evaluate(() => window.iconCalls.map(args => args.extension ?? 'folder').sort()))
        .toEqual(['custom', 'folder', 'log', 'txt']);
    await page.getByRole('button', { name: 'List View' }).click();
    await expect(fileIcon('Alpha.TXT')).toHaveAttribute('src', icon);
    expect(await page.evaluate(() => window.iconCalls.filter(args => args.extension === 'txt').length)).toBe(1);
    const alpha = page.locator('.tauri-entry').filter({ hasText: 'Alpha.TXT' });
    await expect(alpha.locator('.tauri-icon-symlink')).toBeVisible();
    await expect(alpha.locator('.tauri-icon-readonly')).toBeVisible();
    await page.evaluate(icon => { window.updatedIcon = icon; }, previewPng);
    await page.keyboard.press('F5');
    await expect(fileIcon('Alpha.TXT')).toHaveAttribute('src', previewPng);
    await expect(fileIcon('Beta.txt')).toHaveAttribute('src', previewPng);
    await expect(alpha.locator('.tauri-icon-emblem')).toHaveCount(0);
    await expect(alpha).toHaveAccessibleName('Alpha.TXT');
    expect(await page.evaluate(() => window.iconCalls.filter(args => args.extension === 'txt').length)).toBe(2);
    await page.getByRole('button', { name: 'Grid View' }).click();
    await expect(fileIcon('Alpha.TXT')).toHaveAttribute('src', previewPng);
    await expect(alpha.locator('.tauri-icon-emblem')).toHaveCount(0);
});

test('Windows Network browses an entered server and opens an SMB UNC share', async ({ page }) => {
    await page.addInitScript(() => {
        const share = '\\\\server-pi3\\Projects';
        window.networkCalls = [];
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return 'C:\\Users\\Test';
            if (command === 'filesystem_root') return 'C:\\';
            if (command === 'list_directory') return {
                entries: args.path === share ? [{ name: 'Readme.txt', path: share + '\\Readme.txt' }] : [],
                failures: []
            };
            if (command === 'list_devices') return window.connected ? [{
                name: 'Projects on server-pi3', kind: 'network', path: share, rootPath: share,
                mounted: true, unmountId: 'smb://server-pi3/Projects'
            }] : [];
            if (command === 'browse_network') {
                window.networkCalls.push([command, args]);
                return args.server ? [{ name: 'Projects', address: 'smb://server-pi3/Projects', server: false }] : [];
            }
            if (command === 'connect_network' || command === 'unmount_device') {
                window.networkCalls.push([command, args]);
                if (args.reconnect) throw new Error('Authentication required');
                window.connected = command === 'connect_network';
                return window.connected ? share : null;
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    await page.getByRole('button', { name: 'Network', exact: true }).click();
    const network = page.getByRole('region', { name: 'Network', exact: true });
    await expect(network.getByLabel('Connection Type').locator('option')).toHaveText(['Windows Share (SMB)']);
    await network.locator('.tauri-network-tabs').evaluate(element => { element.hidden = false; });
    await network.getByRole('tab', { name: 'Browse', exact: true }).click();
    await network.getByLabel('SMB Server', { exact: true }).fill('server-pi3');
    await network.getByRole('button', { name: 'Show Shares' }).click();
    await network.getByRole('region', { name: 'server-pi3' }).getByRole('button', { name: 'Projects', exact: true }).click();
    await expect(network.getByLabel('Server Address')).toHaveValue('smb://server-pi3/Projects');
    await network.getByLabel('Server Address').fill('\\\\server-pi3\\Projects');
    await network.getByLabel('Username (optional)').fill('DOMAIN\\User');
    await network.getByLabel('Password (optional)').fill('fixture-password');
    await network.getByRole('button', { name: 'Connect', exact: true }).click();
    const connectionAddress = 'smb://DOMAIN%5CUser@server-pi3/Projects';
    await expect(network.getByRole('status', { name: 'Connection status' })).toHaveText('Connected.');
    await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('sfm.network.profiles'))))
        .toEqual({ [connectionAddress]: false });
    await network.getByRole('button', { name: 'Open Projects on server-pi3', exact: true }).click();
    await expect(page.getByText('Readme.txt', { exact: true })).toBeVisible();
    await page.getByRole('tab', { name: 'Network', exact: true }).click();
    await network.getByRole('button', { name: 'Disconnect Projects on server-pi3', exact: true }).click();
    await expect(network.getByText('No connected shares')).toBeVisible();
    expect(await page.evaluate(() => window.networkCalls)).toEqual([
        ['browse_network', { server: null }],
        ['browse_network', { server: 'smb://server-pi3' }],
        ['connect_network', { address: connectionAddress, password: 'fixture-password' }],
        ['unmount_device', { id: 'smb://server-pi3/Projects' }]
    ]);
    await page.reload();
    const saved = network.getByRole('region', { name: 'Saved Connections' });
    const openSaved = saved.getByRole('button', { name: 'Open saved connection server-pi3/Projects' });
    await expect(openSaved).toBeVisible();
    const reconnectCall = ['connect_network', { address: connectionAddress, reconnect: true }];
    await expect.poll(() => page.evaluate(() => window.networkCalls)).toEqual([reconnectCall]);
    await openSaved.click();
    await expect(page.getByText('Readme.txt', { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.networkCalls))
        .toEqual([reconnectCall, ['connect_network', { address: connectionAddress }]]);
    await page.getByRole('tab', { name: 'Network', exact: true }).click();
    await openSaved.click();
    await expect(page.getByText('Readme.txt', { exact: true })).toBeVisible();
    expect(await page.evaluate(() => window.networkCalls))
        .toEqual([reconnectCall, ['connect_network', { address: connectionAddress }]]);
});

test('Windows internal folder drops submit a move and update the source view', async ({ page }) => {
    await page.addInitScript(() => {
        const root = 'C:\\Users\\Test';
        const source = root + '\\Report.txt';
        const folder = root + '\\Folder';
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return root;
            if (command === 'filesystem_root') return 'C:\\';
            if (command === 'copy_supported' || command === 'delete_supported') return true;
            if (command === 'list_directory') return {
                entries: args.path === root ? [
                    { name: 'Report.txt', path: source },
                    { name: 'Folder', path: folder, isDirectory: true, isWritable: true }
                ] : [],
                failures: []
            };
            if (command === 'start_copy') {
                const { progress, ...request } = args;
                window.dropRequest = request;
                const target = folder + '\\Report.txt';
                progress.onmessage({
                    phase: 'finished', result: {
                        completed: [target], movedSources: [source], failures: [], conflicts: [], cancelled: false
                    }, entries: [{ name: 'Report.txt', path: target }]
                });
                return '99';
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const source = page.getByRole('button', { name: 'Report.txt', exact: true });
    const folder = page.getByRole('button', { name: 'Folder', exact: true });
    await dragFileTo(page, source, folder);
    await expect(folder).toHaveClass(/tauri-drop-target/);
    await page.mouse.up();
    await expect(source).toHaveCount(0);
    await expect(page.locator('.footer .msg')).toHaveText('Moved “Report.txt” to “Folder”');
    expect(await page.evaluate(() => window.dropRequest)).toEqual({
        sources: ['C:\\Users\\Test\\Report.txt'], destination: 'C:\\Users\\Test\\Folder',
        moveSources: true, overwrites: []
    });
});

test('Windows Ctrl+Drag to the current folder submits a copy', async ({ page }) => {
    await page.addInitScript(() => {
        Object.defineProperty(navigator, 'platform', { value: 'Win32' });
        const root = 'C:\\Users\\Test';
        const source = root + '\\Report.txt';
        window.__TAURI__ = { core: { invoke: async (command, args = {}) => {
            if (command === 'home_directory') return root;
            if (command === 'filesystem_root') return 'C:\\';
            if (command === 'copy_supported' || command === 'delete_supported') return true;
            if (command === 'list_directory') return {
                entries: args.path === root ? [{ name: 'Report.txt', path: source }] : [],
                failures: []
            };
            if (command === 'start_copy') {
                const { progress, ...request } = args;
                window.dropRequest = request;
                return '100';
            }
            return null;
        } } };
    });
    await page.goto(pathToFileURL(path.resolve(__dirname, '../frontend/renderer/index.html')).href);
    const source = page.getByRole('button', { name: 'Report.txt', exact: true });
    const currentFolder = page.locator('.tauri-tab').first();
    await page.keyboard.down('Control');
    await dragFileTo(page, source, currentFolder);
    await expect(page.locator('.tauri-file-drag-ghost')).toHaveText('Copy Report.txt');
    await page.mouse.up();
    await page.keyboard.up('Control');

    await expect.poll(() => page.evaluate(() => window.dropRequest)).toEqual({
        sources: ['C:\\Users\\Test\\Report.txt'], destination: 'C:\\Users\\Test',
        moveSources: false, overwrites: []
    });
    await expect(source).toBeVisible();
});
