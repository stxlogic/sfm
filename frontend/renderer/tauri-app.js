const invoke = window.sfmBridge.invoke;
const main = document.querySelector('.main');
const fileMenu = document.querySelector('.tauri-file-menu');
const breadcrumbs = document.querySelector('.breadcrumbs');
const backButton = document.querySelector('#btn_back');
const forwardButton = document.querySelector('#btn_forward');
const upButton = document.querySelector('#btn_up');
const message = document.querySelector('.footer .msg');
// WebKitGTK emits AT-SPI text insertion events for input values. Orca needs
// those events to announce a live region without moving keyboard focus.
const spokenStatus = navigator.platform.startsWith('Linux') ? document.createElement('input') : null;
if (spokenStatus) {
    spokenStatus.className = 'tauri-spoken-status';
    spokenStatus.readOnly = true;
    spokenStatus.tabIndex = -1;
    spokenStatus.setAttribute('aria-label', 'File manager status');
    spokenStatus.setAttribute('aria-live', 'polite');
    spokenStatus.setAttribute('aria-atomic', 'true');
    message.setAttribute('aria-live', 'off');
    document.body.append(spokenStatus);
}
const STATUS_DISMISS_MS = 3000;
let statusDismissTimer;
const locationInput = document.querySelector('.location');
const locationSuggestions = document.querySelector('#location-suggestions');
const filterInput = document.querySelector('.filter');
const navigationDiskSpace = document.querySelector('.disk_space');
const hiddenToggle = document.querySelector('.tauri-hidden-toggle');
const viewToggle = document.querySelector('.tauri-view-toggle');
const findButton = document.querySelector('.find_menu .find');
const findMenu = document.querySelector('[data-action="find"]');
const searchForm = document.querySelector('#tauri-search-form');
const searchQuery = searchForm.querySelector('.tauri-search-query');
const searchStop = searchForm.querySelector('.tauri-search-stop');
const searchSubmit = searchForm.querySelector('[type="submit"]');
const searchFilters = searchForm.querySelector('#tauri-search-filters');
const searchOptionsToggle = searchForm.querySelector('.tauri-search-options');
const searchStatus = searchForm.querySelector('.tauri-search-status');
const terminalMenu = document.querySelector('[data-action="terminal"]');
const groupSelect = document.querySelector('.tauri-group-select');
const sortSelect = document.querySelector('.tauri-sort-select');
const sortOptions = Array.from(sortSelect.options, option => option.value);
const sidebar = document.querySelector('.sidebar');
const sidebarPlaceActions = new WeakMap();
const sidebarHandle = document.querySelector('.sidebar_draghandle');
const sidebarMenu = document.querySelector('[data-action="sidebar"]');
const tabHeader = document.querySelector('.tab-header');
const newFolderButton = document.querySelector('.tauri-new-folder');
const renameButton = document.querySelector('.tauri-rename');
const renameTemplate = document.querySelector('#tauri-inline-rename-template');
let renameEditorId = 0;
const deleteMenu = document.querySelector('[data-action="delete"]');
const trashMenu = document.querySelector('[data-action="trash"]');
const deleteDialog = document.querySelector('.tauri-delete-dialog');
const deleteForm = document.querySelector('.tauri-delete-form');
const deleteDescription = document.querySelector('#tauri-delete-description');
const cutButton = document.querySelector('.tauri-cut');
const copyButton = document.querySelector('.tauri-copy');
const pasteButton = document.querySelector('.tauri-paste');
const archiveActions = {
    compress: { button: document.querySelector('.tauri-compress'), label: 'Compress', progress: 'Compressing' },
    extract: { button: document.querySelector('.tauri-extract'), menu: document.querySelector('[data-action="extract"]'), label: 'Extract', progress: 'Extracting' }
};
const zipFormat = { suffix: '.zip', action: 'compress-zip', request: 'compress' };
const archiveFormats = [
    { suffix: '.tar.gz', action: 'compress-gz', request: 'compress-tar-gz' },
    { suffix: '.tar.xz', action: 'compress-xz', request: 'compress-tar-xz' },
    zipFormat
];
const conflictDialog = document.querySelector('.tauri-conflict-dialog');
const conflictList = document.querySelector('.tauri-conflict-list');
const viewDialog = document.querySelector('.tauri-view-dialog');
const networkView = document.querySelector('#tauri-network-template').content.firstElementChild.cloneNode(true);
const settingsView = document.querySelector('#tauri-settings-template').content.firstElementChild.cloneNode(true);
settingsView.append(viewDialog.querySelector('.tauri-appearance-preferences').cloneNode(true));
settingsView.querySelector('[name="hidden"]').closest('label')
    .before(settingsView.querySelector('.tauri-theme-select').closest('label'));
settingsView.querySelector('.tauri-column-preferences')
    .before(settingsView.querySelector('[name="wheelResize"]').closest('label'));
settingsView.querySelector('.tauri-grid-columns legend').textContent = 'Grid View Columns';
settingsView.querySelector('.tauri-list-columns legend').textContent = 'List View Columns';
const archiveDestinationDialog = document.querySelector('.tauri-archive-destination');
const archiveDestinationInput = archiveDestinationDialog.querySelector('input');
const settingsButton = document.querySelector('.toolbar-btn.settings');
const propertiesButton = document.querySelector('.tauri-properties');
const propertiesMenu = document.querySelector('[data-action="properties"]');
const openFolderInTabMenu = document.querySelector('[data-action="open-folder-in-tab"]');
const refreshMenu = document.querySelector('[data-action="refresh"]');
const closeTabMenu = document.querySelector('[data-action="close-tab"]');
const themeSelect = document.querySelector('.tauri-theme-select');
const operationProgress = document.querySelector('.tauri-operation-progress');
const operationProgressTemplate = document.querySelector('#tauri-operation-progress-template');
let nextProgressLabel = 0;
const tabs = [];
const VIRTUAL_THRESHOLD = 1000;
const VIRTUAL_OVERSCAN = 8;
const MTP_STORAGE_RETRIES = [250, 500, 1000, 2000, 2000];
const MTP_STORAGE_HINT = 'Unlock your phone and select File transfer (MTP) in its USB settings.';
let virtualView = null;
const preferenceKeys = {
    hidden: 'sfm.view.showHidden',
    view: 'sfm.view.layout',
    group: 'sfm.view.groupBy',
    sort: 'sfm.view.sort',
    theme: 'sfm.view.theme', gridSize: 'sfm.view.gridIconSize', listSize: 'sfm.view.listIconSize',
    gridColumns: 'sfm.view.gridColumns', listColumns: 'sfm.view.listColumns',
    sidebarWidth: 'sfm.view.sidebarWidth',
    sidebarExpanded: 'sfm.view.sidebarExpanded',
    toolbar: 'sfm.view.showTabToolbar',
    remoteSizes: 'sfm.view.showRemoteFolderSizes',
    wheelResize: 'sfm.view.ctrlWheelResizeIcons'
};

const extraPreferenceDefaults = { toolbar: true, remoteSizes: false, wheelResize: true };
let extraPreferences;

function applyExtraPreferences() {
    extraPreferences = Object.fromEntries(Object.entries(extraPreferenceDefaults).map(([key, fallback]) => [
        key, readPreference(preferenceKeys[key], ['true', 'false'], String(fallback)) === 'true'
    ]));
    document.querySelector('.tab-content-toolbar').classList.toggle('hidden', !extraPreferences.toolbar);
}

// Browser previews use their own local settings. The native app reads them only
// as input for the one-time migration to settings.json.
const nativeConfig = location.protocol !== 'file:';
let configValues = new Map();
let configWrites = Promise.resolve();
let deviceLabels = new Map();

function configValue(key) {
    return nativeConfig ? (configValues.get(key) ?? null) : localStorage.getItem(key);
}

function setConfigValue(key, value, onError, onSaved) {
    if (!nativeConfig) {
        localStorage.setItem(key, value);
        onSaved?.();
        return;
    }
    configValues.set(key, value);
    configWrites = configWrites.then(() => invoke('save_config', { key, value })).then(onSaved, onError);
}

async function initializeConfig() {
    if (!nativeConfig) return;
    const legacy = {};
    for (const key of [...Object.values(preferenceKeys), sessionKey, workspaceKey]) {
        try {
            const value = localStorage.getItem(key);
            if (value !== null && value.length <= MAX_SESSION_BYTES) legacy[key] = value;
        } catch {
            break;
        }
    }
    const saved = await invoke('load_config', { legacy });
    configValues = new Map(Object.entries(saved));
    deviceLabels = new Map(Object.entries(JSON.parse(configValue('sfm.deviceLabels') ?? '{}')));
    themePreference = readPreference(preferenceKeys.theme, themes, 'system');
    gridIconSize = readPreference(preferenceKeys.gridSize, iconSizes, '48');
    listIconSize = readPreference(preferenceKeys.listSize, iconSizes, '24');
    gridColumns = readColumns(preferenceKeys.gridColumns, defaultGridColumns);
    listColumns = readColumns(preferenceKeys.listColumns, defaultListColumns);
    sidebarWidth = readSidebarWidth();
    showHidden = readPreference(preferenceKeys.hidden, ['true', 'false'], 'true') === 'true';
    viewMode = readPreference(preferenceKeys.view, ['grid', 'list'], 'grid');
    groupMode = readPreference(preferenceKeys.group, ['None', 'Type', 'Date Modified', 'Size'], 'None');
    [sortBy, sortDirection] = readPreference(preferenceKeys.sort, sortOptions, 'mtime:desc').split(':');
    workspaceItems = readWorkspace();
    applyExtraPreferences();
    applyViewPreferences();
    restoreSidebarExpanded();
    updateViewControls();
}

function readPreference(key, allowed, fallback) {
    try {
        const value = configValue(key);
        return allowed.includes(value) ? value : fallback;
    } catch (error) {
        console.warn('Could not read view preference', error);
        return fallback;
    }
}

function savePreference(key, value) {
    try {
        setConfigValue(key, value, error => showMessage(`Could not save view preference: ${error?.message || String(error)}`, 'error'));
    } catch (error) {
        showMessage(`Could not save view preference: ${error?.message || String(error)}`, 'error');
    }
}

const sessionKey = 'sfm.session.v1';
const secondaryWindow = window.sfmWindowStartup;
const RECENT_LOCATION = 'Recent';
const DASHBOARD_LOCATION = 'Dashboard';
const SETTINGS_LOCATION = 'Settings';
const PROPERTIES_LOCATION = 'Properties';
const NETWORK_LOCATION = 'Network';
let recentSupported = false;
// ponytail: one snapshot for the app's single supported main window. Separate
// window identities/storage keys are required if native multi-window is added.
const MAX_TABS = 100;
const MAX_HISTORY = 200;
const MAX_SESSION_BYTES = 1024 * 1024;
let sessionSaveTimer = null;
let sessionPersistenceFailed = false;

function validSessionPath(value) {
    return typeof value === 'string' && value.length > 0 && value.length <= 65536
        && !value.includes('\0') && (value.startsWith('/') || /^[A-Za-z]:[\\/]/.test(value)
            || /^\\\\[^\\]+\\[^\\]+/.test(value));
}

function providerURL(value) {
    if (typeof value !== 'string' || value.length > 65536 || /[\x00-\x1f\x7f]|%00/.test(value)
        || !/^(?:smb|sftp|ftp|ftps|afp|nfs|davs?|mtp):\/\//i.test(value) || !URL.canParse(value)) return null;
    const url = new URL(value);
    return url.hostname && !url.password && !value.includes('?') && !value.includes('#') ? url : null;
}

function validBrowsePath(value) {
    return validSessionPath(value) || Boolean(providerURL(value));
}

function isAggregateLocation(path) {
    return path === RECENT_LOCATION || path === DASHBOARD_LOCATION;
}

function entryParent({ path, name }) {
    if (!name) return null;
    return pathParent(path, name);
}

function pathParent(path, expectedName) {
    if (!validSessionPath(path)) return null;
    const separator = path.startsWith('/') ? path.lastIndexOf('/') : Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
    if (expectedName && path.slice(separator + 1) !== expectedName) return null;
    const parent = path.slice(0, separator);
    const location = !parent || /^[A-Za-z]:$/.test(parent) ? path.slice(0, separator + 1) : parent;
    return validSessionPath(location) ? location : null;
}

function isUtilityLocation(path) {
    return path === SETTINGS_LOCATION || path === NETWORK_LOCATION || path === PROPERTIES_LOCATION;
}

function validTabLocation(value) {
    return value !== PROPERTIES_LOCATION && (isAggregateLocation(value) || isUtilityLocation(value) || validBrowsePath(value));
}

function readSession() {
    try {
        const raw = secondaryWindow ? sessionStorage.getItem(sessionKey) : configValue(sessionKey);
        if (!raw || raw.length > MAX_SESSION_BYTES || new TextEncoder().encode(raw).length > MAX_SESSION_BYTES) return null;
        const saved = JSON.parse(raw);
        if (saved?.version !== 1 || !Array.isArray(saved.tabs) || !saved.tabs.length
            || saved.tabs.length > MAX_TABS || !Number.isInteger(saved.activeIndex)
            || saved.activeIndex < 0 || saved.activeIndex >= saved.tabs.length) return null;
        const restored = saved.tabs.map(tab => {
            if (!tab || !validTabLocation(tab.path) || !Array.isArray(tab.history)
                || !tab.history.length || tab.history.length > MAX_HISTORY
                || !tab.history.every(validTabLocation) || !Number.isInteger(tab.historyIndex)
                || tab.historyIndex < 0 || tab.historyIndex >= tab.history.length
                || tab.history[tab.historyIndex] !== tab.path) return null;
            return { path: tab.path, history: tab.history, historyIndex: tab.historyIndex,
                scrollTop: Number.isFinite(tab.scrollTop) && tab.scrollTop >= 0 && tab.scrollTop <= 1e9 ? tab.scrollTop : 0 };
        });
        if (restored.some(tab => !tab)) return null;
        return { tabs: restored, activeIndex: saved.activeIndex };
    } catch (error) {
        console.warn('Could not restore tab session', error);
        return null;
    }
}

function rememberView() {
    const tab = activeTab();
    if (tab?.status === 'ready') tab.scrollTop = main.scrollTop;
}

function saveSession() {
    directoryWatch?.sync();
    const savedTabs = tabs.filter(tab => tab.saved);
    if (!savedTabs.length) return;
    try {
        const value = JSON.stringify({ version: 1,
            activeIndex: Math.max(0, savedTabs.indexOf(activeTab())),
            tabs: savedTabs.map(tab => ({ ...tab.saved,
                scrollTop: tab.path === tab.saved.path ? (tab.search?.base.scrollTop ?? tab.scrollTop) : 0 })) });
        if (new TextEncoder().encode(value).length > MAX_SESSION_BYTES) throw new Error('Session exceeds the 1 MiB storage limit');
        if (secondaryWindow) {
            sessionStorage.setItem(sessionKey, value);
            sessionPersistenceFailed = false;
        } else {
            setConfigValue(sessionKey, value, reportSessionSaveError, () => { sessionPersistenceFailed = false; });
        }
    } catch (error) {
        reportSessionSaveError(error);
    }
}

function reportSessionSaveError(error) {
    if (!sessionPersistenceFailed) showMessage(`Could not save tab session: ${error?.message || String(error)}`, 'error');
    sessionPersistenceFailed = true;
}

function restoreSession() {
    const saved = readSession();
    if (!saved) { createTab(secondaryWindow?.path ?? homePath); return; }
    saved.tabs.forEach(snapshot => {
        const tab = newTab(snapshot.path, snapshot);
        tab.savedNetworkAddress = savedNetworkAddress(snapshot.path);
        if (tab.savedNetworkAddress) tab.status = 'network-disconnected';
        tabs.push(tab);
    });
    activeTabId = tabs[saved.activeIndex].id;
    renderActiveTab();
    // Load the active folder first; each reply still belongs to its own tab/request.
    const active = activeTab();
    const pending = [active, ...tabs.filter(tab => tab !== active)];
    void Promise.all(Array.from({ length: Math.min(4, pending.length) }, async () => {
        while (pending.length) {
            const tab = pending.shift();
            if (!tabs.includes(tab) || tab.requestId !== 0 || tab.savedNetworkAddress) continue;
            await loadDirectory(tab, tab.path, { addHistory: false, historyIndex: tab.historyIndex, restore: true });
        }
    }));
}

const themes = ['system', 'light', 'dark', 'modern-light', 'modern-dark', 'slate'];
const builtinThemes = themes.slice(0, 5);
const iconSizes = ['16', '24', '32', '48', '64', '96', '128'];
const columns = [
    { key: 'name', label: 'Name', width: 120 },
    { key: 'location', label: 'Location', width: 240 },
    { key: 'size', label: 'Size', width: 110 },
    { key: 'mtime', label: 'Modified', width: 180 },
    { key: 'ctime', label: 'Changed', width: 180 },
    { key: 'atime', label: 'Accessed', width: 180 },
    { key: 'type', label: 'Type', width: 180 },
    { key: 'count', label: 'Items', width: 80 }
];
const defaultGridColumns = ['name', 'size', 'mtime', 'type'];
const defaultListColumns = ['name', 'size', 'mtime'];
const MIN_SIDEBAR_WIDTH = 180;
const MAX_SIDEBAR_WIDTH = 400;
const MIN_WORKSPACE_WIDTH = 360;

function readColumns(key, fallback) {
    try {
        const value = JSON.parse(configValue(key));
        if (!Array.isArray(value) || value.length > columns.length
            || value.some(field => !columns.some(column => column.key === field))) return [...fallback];
        if (key === preferenceKeys.listColumns) return [...new Set(['name', ...value])];
        return columns.filter(column => column.key === 'name' || value.includes(column.key)).map(column => column.key);
    } catch { return [...fallback]; }
}

let themePreference = readPreference(preferenceKeys.theme, themes, 'system');
let gridIconSize = readPreference(preferenceKeys.gridSize, iconSizes, '48');
let listIconSize = readPreference(preferenceKeys.listSize, iconSizes, '24');
let gridColumns = readColumns(preferenceKeys.gridColumns, defaultGridColumns);
let listColumns = readColumns(preferenceKeys.listColumns, defaultListColumns);
const systemTheme = window.matchMedia('(prefers-color-scheme: dark)');
let desktopColorScheme = null;
let stopWatchingSystemTheme;

async function loadThemeManifest() {
    try {
        const response = await fetch(new URL('styles/themes.json', document.baseURI));
        if (!response.ok) throw new Error(`Theme manifest request failed (${response.status})`);
        const manifest = await response.json();
        if (!Array.isArray(manifest)) throw new Error('Theme manifest must be an array');
        const seen = new Set(builtinThemes);
        for (const theme of manifest) {
            if (!theme || typeof theme.id !== 'string' || !/^[a-z0-9-]+$/.test(theme.id)
                || typeof theme.name !== 'string' || !theme.name.trim()
                || typeof theme.path !== 'string' || !/^styles\/themes\/[a-z0-9-]+\.css$/.test(theme.path)
                || seen.has(theme.id)) continue;
            seen.add(theme.id);
            themes.push(theme.id);
            const link = document.createElement('link');
            link.rel = 'stylesheet';
            link.href = theme.path;
            link.dataset.themeStylesheet = theme.id;
            document.head.append(link);
            for (const select of [themeSelect, settingsView.querySelector('.tauri-theme-select')]) {
                select.add(new Option(theme.name, theme.id));
            }
        }
    } catch (error) {
        console.warn('Could not load theme manifest', error);
    }
}

function applyTheme() {
    const root = document.documentElement;
    const dark = desktopColorScheme === null ? systemTheme.matches : desktopColorScheme === 'dark';
    if (themePreference === 'system') delete root.dataset.theme;
    else root.dataset.theme = themePreference;
    root.classList.toggle('theme-dark', themePreference === 'system' && dark);
    root.classList.toggle('theme-light', themePreference === 'system' && !dark);
}

async function watchSystemTheme() {
    const update = scheme => {
        desktopColorScheme = scheme === 'dark' || scheme === 'light' ? scheme : null;
        if (themePreference === 'system') applyTheme();
    };
    let receivedChange = false;
    stopWatchingSystemTheme = await window.sfmBridge.onSystemThemeChanged(scheme => {
        receivedChange = true;
        update(scheme);
    });
    const scheme = await invoke('system_color_scheme');
    if (!receivedChange) update(scheme);
}

function applyViewPreferences() {
    const root = document.documentElement;
    applyTheme();
    root.style.setProperty('--grid-icon-size', `${gridIconSize}px`);
    root.style.setProperty('--list-icon-size', `${listIconSize}px`);
    const visible = listColumns.map(key => columns.find(column => column.key === key));
    const detailWidths = visible.filter(column => column.key !== 'name').map(column => `${column.width}px`);
    root.style.setProperty('--list-columns', [`${listIconSize}px`, 'minmax(120px, 1fr)', ...detailWidths].join(' '));
    root.style.setProperty('--list-min-width', `${Number(listIconSize) + visible.reduce((sum, column) => sum + column.width + 8, 0) + 32}px`);
    for (const preferences of [viewDialog, settingsView]) {
        preferences.querySelector('.tauri-theme-select').value = themePreference;
        preferences.querySelector('.tauri-grid-size').value = gridIconSize;
        preferences.querySelector('.tauri-list-size').value = listIconSize;
        for (const mode of ['grid', 'list']) {
            preferences.querySelectorAll(`.tauri-${mode}-columns input`).forEach(input => {
                input.checked = (mode === 'grid' ? gridColumns : listColumns).includes(input.value);
            });
        }
    }
}

function columnText(entry, key) {
    if (key === 'name') return entry.name;
    if (key === 'size') return entry.isDirectory ? '-' : formatSize(entry.size);
    if (['mtime', 'ctime', 'atime'].includes(key)) return formatModified(entry[key]);
    if (key === 'type') return entry.contentType || '-';
    if (key === 'location') return entry.location || '-';
    return Number.isFinite(entry.count) ? String(entry.count) : '-';
}

let activeTabId = null;
let nextTabId = 1;
let homePath = '';
let filesystemPath = '';
let userPlaces = [];
let devices = [];
const unavailableDeviceRoots = new Set();
let deviceStatus = 'Loading devices…';
let deviceRefreshPending = false;
const deviceSpaceProbes = new Map();
let activeDeviceSpaceProbes = 0;
const deviceSpaceRetryMs = 30_000;
let fileMenuContext = null;
let deviceRefreshQueued = false;
let deviceRefreshTimer;
let devicePollTimer;
let stopWatchingDevices;
let directoryWatch;
let stopWatchingFileDrops;
let deviceMount = null;
let deviceUnmount = null;
let sidebarExpanded = true;
let sidebarWidth = readSidebarWidth();
let showHidden = readPreference(preferenceKeys.hidden, ['true', 'false'], 'true') === 'true';
let viewMode = readPreference(preferenceKeys.view, ['grid', 'list'], 'grid');
let groupMode = readPreference(preferenceKeys.group, ['None', 'Type', 'Date Modified', 'Size'], 'None');
let [sortBy, sortDirection] = readPreference(preferenceKeys.sort, sortOptions, 'mtime:desc').split(':');
let renameSession = null;
let deleteSupported = false;
let deleteConfirmation = null;
let copyClipboard = [];
let clipboardMode = 'copy';
let cutPaths = new Set();
const activeOperations = new Set();
const waitingTransfers = new Set();
const MAX_ACTIVE_OPERATIONS = 4;
const MAX_WAITING_TRANSFERS = 32;
let operationReleases = 0;
const pendingCopyConflicts = [];
let copySupported = false;
let zipCompressionSupported = false;
let conflictSession = null;
const nativeIconCache = new Map();
const nativeIconQueue = [];
let nativeIconActive = 0;
let nativeIconGeneration = 0;
let stopWatchingIconTheme;
const nativeIconTargets = new WeakMap();
function observeNativeIcons(entries, observer) {
    for (const observed of entries) {
        if (!observed.isIntersecting) continue;
        observer.unobserve(observed.target);
        const request = nativeIconTargets.get(observed.target);
        if (request) loadNativeIcon(observed.target, request);
    }
}
const nativeIconObserver = typeof IntersectionObserver === 'function'
    ? new IntersectionObserver(observeNativeIcons, { root: main, rootMargin: '100px' }) : null;
const workspaceIconObserver = typeof IntersectionObserver === 'function'
    ? new IntersectionObserver(observeNativeIcons, { root: sidebar }) : null;

function nativeIconFor(wrap, args) {
    const key = args.isDirectory ? (args.folderIcon ? `folder:${args.folderIcon}` : 'inode/directory')
        : args.extension === undefined ? args.contentType : `extension:${args.extension}`;
    const cached = nativeIconCache.get(key);
    if (cached) {
        if (!cached.settled) cached.targets.add(wrap);
        return cached.promise;
    }
    if (nativeIconCache.size >= 128 || nativeIconQueue.length >= 128) return Promise.resolve(null);
    const request = { key, args, targets: new Set([wrap]), settled: false };
    request.promise = new Promise(resolve => {
        request.resolve = resolve;
        nativeIconQueue.push(request);
    });
    nativeIconCache.set(key, request);
    drainNativeIcons();
    return request.promise;
}

function drainNativeIcons() {
    while (nativeIconActive < 4 && nativeIconQueue.length) {
        const request = nativeIconQueue.shift();
        if (![...request.targets].some(target => target.isConnected)) {
            nativeIconCache.delete(request.key);
            request.targets.clear();
            request.resolve(null);
            continue;
        }
        nativeIconActive++;
        invoke('system_file_icon', request.args)
            .then(value => {
                const valid = typeof value === 'string' && value.length <= 1_500_000
                    && /^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(value);
                if (!valid && nativeIconCache.get(request.key) === request) nativeIconCache.delete(request.key);
                request.resolve(valid ? value : null);
            }, () => {
                if (nativeIconCache.get(request.key) === request) nativeIconCache.delete(request.key);
                request.resolve(null);
            })
            .finally(() => {
                request.settled = true;
                request.targets.clear();
                nativeIconActive--;
                drainNativeIcons();
            });
    }
}

function loadNativeIcon(wrap, { args }) {
    const generation = nativeIconGeneration;
    nativeIconFor(wrap, args).then(source => {
        if (!source || !wrap.isConnected || generation !== nativeIconGeneration) return;
        const fallback = wrap.querySelector('.tauri-entry-icon');
        if (!fallback || fallback.classList.contains('tauri-image-preview')) return;
        const image = document.createElement('img');
        image.className = 'tauri-entry-icon';
        image.alt = '';
        image.onload = () => {
            if (generation === nativeIconGeneration && wrap.isConnected && fallback.parentNode === wrap) {
                fallback.replaceWith(image);
            }
        };
        image.src = source;
    });
}

function refreshNativeIcons(root = document) {
    nativeIconGeneration++;
    nativeIconCache.clear();
    for (const request of nativeIconQueue.splice(0)) {
        request.targets.clear();
        request.resolve(null);
    }
    for (const wrap of root.querySelectorAll('.tauri-icon-wrap')) {
        const request = nativeIconTargets.get(wrap);
        const icon = wrap.querySelector('.tauri-entry-icon');
        if (!request || !icon || icon.classList.contains('tauri-image-preview')) continue;
        if (icon !== request.fallback) icon.replaceWith(request.fallback);
        const observer = sidebar.contains(wrap) ? workspaceIconObserver : nativeIconObserver;
        if (observer) observer.observe(wrap);
        else loadNativeIcon(wrap, request);
    }
}

// The cache stores bounded thumbnail data, never original raster files.
const previewCache = new Map();
const previewRequests = new Map();
const previewQueue = [];
const previewTargets = new WeakMap();
let previewCacheBytes = 0;
let previewActive = 0;
let previewId = 0;
let pruneTimer;
const pendingPreview = new WeakMap();
const previewObserver = typeof IntersectionObserver === 'function' ? new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) {
        const entry = previewTargets.get(target);
        if (isIntersecting && entry && target.isConnected) loadImagePreview(target, entry);
        else detachPreview(target);
    }
}, { root: main, rootMargin: '100px' }) : null;

function detachPreview(target) {
    if (pendingPreview.get(target)?.targets.delete(target)) schedulePreviewPrune();
}

function unobservePreview(target) {
    previewObserver?.unobserve(target);
    detachPreview(target);
}

function disconnectPreviews() {
    previewObserver?.disconnect();
    schedulePreviewPrune();
}

function schedulePreviewPrune() {
    // A grid/list switch can immediately reuse the same in-flight request.
    if (pruneTimer || !previewRequests.size) return;
    pruneTimer = setTimeout(() => {
        pruneTimer = null;
        for (const request of previewRequests.values()) {
            for (const target of request.targets) {
                if (!target.isConnected) request.targets.delete(target);
            }
            if (request.targets.size) continue;
            previewRequests.delete(request.key);
            if (request.id) {
                request.controller.abort();
                void invoke('cancel_image_preview', { id: request.id }).catch(() => {});
            } else {
                previewQueue.splice(previewQueue.indexOf(request), 1);
            }
        }
    }, 80);
}

function cachePreview(key, source) {
    if (previewCache.has(key)) {
        previewCacheBytes -= (previewCache.get(key)?.length || 0) * 2;
        previewCache.delete(key);
    }
    previewCache.set(key, source);
    previewCacheBytes += (source?.length || 0) * 2;
    while (previewCache.size > 128 || previewCacheBytes > 12 * 1024 * 1024) {
        const oldest = previewCache.keys().next().value;
        previewCacheBytes -= (previewCache.get(oldest)?.length || 0) * 2;
        previewCache.delete(oldest);
    }
}

function decodePreview(source, signal) {
    if (signal.aborted) return null;
    if (typeof source !== 'string' || source.length > 1_500_000
        || !/^data:image\/(?:png|svg\+xml);base64,[A-Za-z0-9+/]+={0,2}$/.test(source)) return Promise.resolve(null);
    return new Promise(resolve => {
        const image = new Image();
        image.decoding = 'async';
        const finish = value => {
            clearTimeout(timer);
            image.onload = image.onerror = null;
            image.src = '';
            resolve(value);
        };
        const timer = setTimeout(() => finish(null), 5000);
        signal.addEventListener('abort', () => finish(null), { once: true });
        image.onload = () => finish(source);
        image.onerror = () => finish(null);
        image.src = source;
    });
}

function drainImagePreviews() {
    while (previewActive < 4 && previewQueue.length) {
        const request = previewQueue.shift();
        if (![...request.targets].some(target => target.isConnected)) {
            previewRequests.delete(request.key);
            continue;
        }
        previewActive++;
        request.id = ++previewId;
        request.controller = new AbortController();
        const { signal } = request.controller;
        invoke('image_preview', { path: request.path, id: request.id })
            .then(source => decodePreview(source, signal), () => null)
            .then(source => {
                if (signal.aborted) return;
                cachePreview(request.key, source);
                for (const target of request.targets) showPreview(target, source);
            }).finally(() => {
                if (previewRequests.get(request.key) === request) previewRequests.delete(request.key);
                request.targets.clear();
                previewActive--;
                drainImagePreviews();
            });
    }
}

function loadImagePreview(wrap, entry) {
    const key = JSON.stringify([entry.path, entry.previewGeneration, entry.size, entry.mtime]);
    if (previewCache.has(key)) {
        const source = previewCache.get(key);
        cachePreview(key, source);
        showPreview(wrap, source);
        return;
    }
    let request = previewRequests.get(key);
    if (!request) {
        if (previewQueue.length >= 128) return;
        request = { key, path: entry.path, targets: new Set() };
        previewRequests.set(key, request);
        previewQueue.push(request);
    }
    pendingPreview.set(wrap, request);
    request.targets.add(wrap);
    drainImagePreviews();
}

function showPreview(wrap, source) {
    previewObserver?.unobserve(wrap);
    pendingPreview.delete(wrap);
    if (!source || !wrap.isConnected) return;
    const image = new Image();
    image.className = 'tauri-entry-icon tauri-image-preview';
    image.alt = '';
    image.decoding = 'async';
    image.onload = () => {
        if (wrap.isConnected) wrap.querySelector('.tauri-entry-icon')?.replaceWith(image);
    };
    image.src = source;
}

let previewGeneration = 0;

const folderSizeResults = new WeakMap();
const folderSizeTargets = new WeakMap();
const folderSizeQueue = new Set();
let folderSizeActive = false;
let folderSizeRequest = null;
let folderSizeSortFrame = null;
let nextFolderSizeId = Date.now() * 1000;
const folderSizeObserver = new IntersectionObserver(changes => {
    for (const { target, isIntersecting } of changes) {
        if (isIntersecting) folderSizeQueue.add(target);
        else folderSizeQueue.delete(target);
    }
    void scanFolderSizes();
}, { root: main });

function folderSizeUnavailable(entry) {
    if (entry.isLossy || !validSessionPath(entry.path)) return 'Unavailable for this path';
    if (entry.isSymlink) return 'Unavailable for symbolic links';
    const path = devicePathKey(entry.path);
    if (!extraPreferences.remoteSizes && (/\/\.?(?:gvfs|sftp)(?:\/|$)/i.test(entry.path)
        || entry.path.startsWith('\\\\') || devices.some(device => {
            if (device.kind !== 'network' || !device.mounted || !validSessionPath(device.path)) return false;
            const mount = devicePathKey(device.path);
            return path === mount || path.startsWith(`${mount}/`);
        }))) {
        return 'Unavailable for remote folders';
    }
    return '';
}

function showFolderSize(target, result) {
    const inProperties = target.closest('.tauri-properties-view');
    if (!target.isConnected) return;
    if (!target.matches('.tauri-entry')) {
        target.textContent = result.error ? (inProperties ? result.error : '—') : formatSize(result.bytes);
        target.title = result.error || '';
    }
    if (!inProperties) {
        folderSizeObserver.unobserve(target);
        folderSizeTargets.delete(target);
    } else {
        target.nextElementSibling.hidden = true;
    }
}

function cancelFolderSize(target = folderSizeRequest?.target) {
    if (target) folderSizeQueue.delete(target);
    if (!folderSizeRequest || folderSizeRequest.target !== target || folderSizeRequest.cancelled) return;
    folderSizeRequest.cancelled = true;
    void invoke('cancel_folder_size', { id: folderSizeRequest.id }).catch(() => {});
}

async function scanFolderSizes() {
    if (folderSizeActive) return;
    folderSizeActive = true;
    try {
        for (const target of folderSizeQueue) {
            folderSizeQueue.delete(target);
            if (!target.isConnected || target.dataset.cancelled) continue;
            const entry = folderSizeTargets.get(target);
            if (!entry || folderSizeUnavailable(entry)) continue;
            let result = folderSizeResults.get(entry);
            if (!result) {
                const request = { target, id: ++nextFolderSizeId, cancelled: false };
                folderSizeRequest = request;
                try {
                    result = { bytes: await invoke('folder_size', { path: entry.path, id: request.id }) };
                } catch (error) {
                    result = { error: String(error?.message || error) };
                } finally {
                    folderSizeRequest = null;
                }
                if (request.cancelled) continue;
                folderSizeResults.set(entry, result);
                if (Number.isFinite(result.bytes) && sortBy === 'size' && main.contains(target)
                    && !target.closest('.tauri-properties-view') && folderSizeSortFrame === null) {
                    const tab = activeTab();
                    const entries = tab.entries;
                    folderSizeSortFrame = requestAnimationFrame(() => {
                        folderSizeSortFrame = null;
                        if (tab !== activeTab() || entries !== tab.entries || sortBy !== 'size') return;
                        tab.renderedView = null;
                        renderActiveTab({
                            reuseEntries: new Set(entries.map(entry => entry.path)),
                            preserveStatus: true
                        });
                    });
                }
            }
            showFolderSize(target, result);
        }
    } finally {
        folderSizeActive = false;
    }
}

function disconnectFolderSizeCards() {
    folderSizeObserver.disconnect();
    folderSizeQueue.clear();
    cancelFolderSize();
}

function unobserveFolderSizeCard(card) {
    const size = folderSizeTargets.has(card) ? card : card.querySelector('[data-column="size"]');
    if (!size) return;
    folderSizeObserver.unobserve(size);
    cancelFolderSize(size);
}

function itemCount(count, name = 'item') {
    return `${count.toLocaleString()} ${name}${count === 1 ? '' : 's'}`;
}

function selectionMessage(tab) {
    const selected = tab.entries.filter(entry => tab.selected.has(entry.path));
    if (!selected.length) return '';
    const folders = selected.filter(entry => entry.isDirectory).length;
    const files = selected.filter(entry => !entry.isDirectory);
    let text = selected.length === 1
        ? `“${selected[0].displayName || selected[0].name}” selected`
        : folders
            ? `${itemCount(folders, 'folder')} selected${files.length ? `, ${itemCount(files.length, 'other item')} selected` : ''}`
            : `${itemCount(files.length)} selected`;
    const sizes = files.map(entry => entry.size).filter(size => Number.isFinite(size) && size >= 0);
    if (sizes.length) text += ` (${formatSize(sizes.reduce((sum, size) => sum + size, 0)).replace(' Bytes', ' bytes')})`;
    return text;
}

function listingMessage(tab, showCount = true) {
    if (!tab) return 'No folder open';
    if (tab.status === 'loading') return `Loading ${tab.path}...`;
    if (tab.status === 'error') return `Could not open ${tab.path}: ${tab.error}`;
    if (tab.status === 'device-unavailable') return 'Device unavailable';
    if (!tab.search && isMtpRoot(tab.path) && !tab.entries.length && !tab.failures.length) return 'Phone storage unavailable';
    const selection = tab.selected.size ? selectionMessage(tab) : '';
    if (tab.search) return selection;
    if (!showCount && !tab.failures.length && !tab.restoreNotice) return selection;
    const visible = tab.entries.filter(entry => (showHidden || !entry.isHidden)
        && entry.name.toLocaleLowerCase().includes(tab.filter.toLocaleLowerCase())).length;
    return `${selection || itemCount(visible)}${tab.failures.length ? `, ${tab.failures.length} could not be read` : ''}${tab.restoreNotice ? `. ${tab.restoreNotice}` : ''}`;
}

function showListingStatus(tab, showCount = true) {
    const state = !tab ? 'info' : tab.status === 'loading' ? 'pending'
        : tab.status === 'error' || tab.status === 'device-unavailable' ? 'error'
            : tab.failures.length || tab.restoreNotice ? 'warning' : 'listing';
    const text = listingMessage(tab, showCount);
    showMessage(text, state, state === 'listing' && !tab.selected.size);
}

function updateStatusPanel() {
    const emptyMessage = !message.textContent;
    message.toggleAttribute('data-empty', emptyMessage);
    operationProgress.toggleAttribute('data-empty', emptyMessage && operationProgress.childElementCount === 1);
}

function showMessage(text, state = 'info', transient = false) {
    clearTimeout(statusDismissTimer);
    message.dataset.state = state;
    if (message.textContent !== text) {
        message.textContent = text;
        message.title = text;
        if (spokenStatus) spokenStatus.value = text;
        updateStatusPanel();
    }
    if (transient && text) {
        statusDismissTimer = setTimeout(() => showListingStatus(activeTab(), false), STATUS_DISMISS_MS);
    }
}

function markCutEntry(card) {
    const cut = cutPaths.has(card.dataset.path);
    card.classList.toggle('tauri-cut-entry', cut);
    if (cut) card.setAttribute('aria-description', 'Cut for move');
    else card.removeAttribute('aria-description');
}

function updateCutMarkers() {
    cutPaths = new Set(clipboardMode === 'move' ? copyClipboard.map(entry => entry.path) : []);
    main.querySelectorAll('.tauri-entry').forEach(markCutEntry);
}

function activeTab() {
    return tabs.find(tab => tab.id === activeTabId) || null;
}

function operationPaths(entries, mode, destination, archiveFormat = zipFormat) {
    const reads = new Set();
    const writes = new Set();
    const transferDirectory = destination ? devicePathKey(destination) : null;
    if (Object.hasOwn(archiveActions, mode)) {
        for (const entry of entries) reads.add(devicePathKey(entry.path));
        const name = entries[0].name;
        const dot = name.lastIndexOf('.');
        const stem = dot > 0 ? name.slice(0, dot) : name;
        const output = mode === 'compress' ? stem + archiveFormat.suffix : archiveStem(name);
        writes.add(`${transferDirectory}/${output}`);
        return { reads, writes, transferDirectory };
    }
    for (const entry of entries) {
        const path = devicePathKey(entry.path);
        (mode === 'copy' ? reads : writes).add(path);
        const separator = path.lastIndexOf('/');
        if (transferDirectory !== null && (mode !== 'copy' || path.slice(0, separator) !== transferDirectory)) {
            writes.add(`${transferDirectory}/${path.slice(separator + 1)}`);
        }
    }
    return { reads, writes, transferDirectory };
}

function operationConflicts({ reads, writes, transferDirectory }) {
    if (!activeOperations.size) return false;
    const overlaps = (paths, other) => {
        const hasAncestor = (children, parents) => {
            if (!parents.size) return false;
            for (let path of children) {
                for (;;) {
                    if (parents.has(path)) return true;
                    const separator = path.lastIndexOf('/');
                    if (separator < 0) break;
                    path = path.slice(0, separator);
                }
            }
            return false;
        };
        return hasAncestor(paths, other) || hasAncestor(other, paths);
    };
    return [...activeOperations].some(({ paths }) => (transferDirectory !== null && transferDirectory === paths.transferDirectory)
        || overlaps(writes, paths.writes) || overlaps(writes, paths.reads) || overlaps(reads, paths.writes));
}

function mountOperationProgress(session, label, status, determinate, waiting = false) {
    showMessage('');
    const row = operationProgressTemplate.content.firstElementChild.cloneNode(true);
    session.row = row;
    session.progress = {
        status: row.querySelector('.progress_status'),
        bar: row.querySelector('.progress_bar'),
        cancel: row.querySelector('.progress_cancel')
    };
    const { status: text, bar, cancel } = session.progress;
    text.id = operationProgress.querySelector('.progress') ? `tauri-progress-status-${++nextProgressLabel}` : 'tauri-progress-status';
    bar.setAttribute('aria-describedby', text.id);
    row.setAttribute('aria-label', label);
    const target = row.querySelector('.tauri-operation-target');
    target.textContent = label;
    target.title = label;
    text.textContent = status;
    if (!determinate) bar.removeAttribute('value');
    cancel.addEventListener('click', () => void cancelOperation(session));
    bar.hidden = waiting;
    if (!waiting) activeOperations.add(session);
    operationProgress.append(row);
    if (!waiting) watchFilesystemProgress(session);
    updateStatusPanel();
    updateActionButtons();
}

const FILESYSTEM_STALL_MS = 20000;

function watchFilesystemProgress(session) {
    clearTimeout(session.filesystemTimer);
    session.filesystemTimer = setTimeout(() => {
        const label = session.row.getAttribute('aria-label');
        const notice = `The filesystem is taking too long to respond. ${label} is still waiting.`;
        session.progress.status.textContent = notice;
        session.filesystemNotice = notice;
        showMessage(notice, 'error');
    }, FILESYSTEM_STALL_MS);
}

async function runFilesystemWrite(command, args, description, isCurrent) {
    const timer = setTimeout(() => {
        if (isCurrent()) showMessage(`The filesystem is taking too long to respond. ${description} is still waiting.`, 'error');
    }, FILESYSTEM_STALL_MS);
    try {
        return await invoke(command, args);
    } finally {
        clearTimeout(timer);
    }
}

function releaseOperation(session) {
    if (activeOperations.delete(session)) {
        operationReleases++;
        queueMicrotask(startWaitingTransfers);
    }
}

function unmountOperationProgress(session) {
    session.finished = true;
    clearTimeout(session.filesystemTimer);
    if (message.textContent === session.filesystemNotice) showMessage('');
    releaseOperation(session);
    session.row.remove();
    updateStatusPanel();
}

async function cancelOperation(session) {
    if (session.finished || session.cancelRequested) return;
    if (waitingTransfers.delete(session)) {
        unmountOperationProgress(session);
        updateActionButtons();
        return;
    }
    const { status, cancel } = session.progress;
    session.cancelRequested = true;
    cancel.disabled = true;
    status.textContent = 'Cancelling...';
    if (session.id === null) return;
    try {
        await invoke(session.mode === 'delete' ? 'cancel_delete' : 'cancel_copy', { id: session.id });
    } catch (error) {
        if (session.finished) return;
        session.cancelRequested = false;
        cancel.disabled = false;
        status.textContent = `Could not cancel: ${error?.message || String(error)}`;
    }
}

function updateActionButtons() {
    const tab = activeTab();
    const canSelect = !!tab && tab.status === 'ready' && !tab.busy
        && !conflictDialog.open && !viewDialog.open;
    const available = canSelect && !activeOperations.size;
    const folderLocation = validSessionPath(tab?.path);
    const capabilities = tab?.filesystemCapabilities;
    const canWrite = folderLocation && capabilities?.writeEntries !== false;
    newFolderButton.disabled = !available || Boolean(tab?.search) || !canWrite;
    settingsButton.disabled = !available;

    propertiesButton.disabled = !available || Boolean(providerURL(tab?.path)) || (!folderLocation && !tab.selected.size);
    propertiesMenu.classList.toggle('disabled', propertiesButton.disabled);
    propertiesMenu.setAttribute('aria-disabled', String(propertiesButton.disabled));
    const folder = tab?.selected.size === 1 && tab.entries.find(entry => tab.selected.has(entry.path));
    const canOpenFolderInTab = folder?.isDirectory === true && !folder.isLossy && canActivateEntry(tab);
    openFolderInTabMenu.classList.toggle('disabled', !canOpenFolderInTab);
    openFolderInTabMenu.setAttribute('aria-disabled', String(!canOpenFolderInTab));
    const selectedEntries = canSelect ? selectedSafeEntries(tab) : null;
    const canMutateSelection = canWrite
        || (isAggregateLocation(tab?.path) && selectedEntries?.every(entry => entryParent(entry)));
    const canDelete = canMutateSelection && !tab?.search && !!selectedEntries?.length
        && !operationConflicts(operationPaths(selectedEntries, 'delete'));
    renameButton.disabled = !canDelete;
    const deleteDisabled = !deleteSupported || !canDelete || trashBusy;
    deleteMenu.classList.toggle('disabled', deleteDisabled);
    deleteMenu.setAttribute('aria-disabled', String(deleteDisabled));
    trashMenu.hidden = !!selectedEntries?.length && (windowsNetwork()
        ? selectedEntries.some(entry => !/^[A-Za-z]:[\\/]/.test(entry.path) || entry.isSymlink)
        : !navigator.platform.startsWith('Linux') || selectedEntries.some(entry => !entry.path.startsWith('/')));
    trashButton.disabled = deleteDisabled || trashMenu.hidden;
    trashMenu.classList.toggle('disabled', trashButton.disabled);
    trashMenu.setAttribute('aria-disabled', String(trashButton.disabled));
    const canTransferSelection = copySupported && Boolean(selectedEntries?.length);
    copyButton.disabled = !canTransferSelection;
    cutButton.disabled = !canTransferSelection || !deleteSupported || !canDelete;
    const moveAlreadySubmitted = clipboardMode === 'move'
        && [...activeOperations, ...waitingTransfers].some(session => session.clipboard === copyClipboard);
    const canPaste = folderLocation && capabilities?.copyInto !== false
        && (clipboardMode !== 'move' || capabilities?.moveInto !== false);
    pasteButton.disabled = !canPaste || Boolean(tab?.search) || !copySupported || !canSelect || !copyClipboard.length || moveAlreadySubmitted
        || waitingTransfers.size >= MAX_WAITING_TRANSFERS;
    const supportsFullArchives = copySupported && (!windowsNetwork() || zipCompressionSupported);
    for (const [mode, { button }] of Object.entries(archiveActions)) {
        const hasDestination = folderLocation || (isAggregateLocation(tab?.path)
            && selectedEntries?.every(entry => entryParent(entry)));
        const supported = supportsFullArchives || zipCompressionSupported;
        button.disabled = !hasDestination || Boolean(tab?.search) || !supported || !selectedEntries?.length
            || waitingTransfers.size >= MAX_WAITING_TRANSFERS
            || (mode === 'extract' && !selectedEntries.every(isArchiveEntry));
    }
    const canOpenTerminal = Boolean(folderLocation && tab && canActivateEntry(tab));
    const canAddWorkspace = canOpenTerminal || Boolean(canSelect && selectedEntries?.length);
    addWorkspaceMenu.classList.toggle('disabled', !canAddWorkspace);
    addWorkspaceMenu.setAttribute('aria-disabled', String(!canAddWorkspace));
    const canSearch = Boolean(validBrowsePath(tab?.path) && canActivateEntry(tab));
    findButton.disabled = !canSearch;
    findMenu.classList.toggle('disabled', !canSearch);
    findMenu.setAttribute('aria-disabled', String(!canSearch));
    terminalMenu.classList.toggle('disabled', !canOpenTerminal);
    terminalMenu.setAttribute('aria-disabled', String(!canOpenTerminal));
    for (const { menu, mode, format } of archiveMenuActions) {
        const disabled = archiveActions[mode].button.disabled
            || (mode === 'compress' && format !== zipFormat && !supportsFullArchives);
        menu.classList.toggle('disabled', disabled);
        menu.setAttribute('aria-disabled', String(disabled));
    }
}

function archiveStem(name) {
    const suffix = name.match(/\.(?:tar\.(?:gz|xz|bz2)|tgz|tar|zip|7z|gz|xz|bz2)$/i);
    return suffix?.index > 0 ? name.slice(0, suffix.index) : '';
}

function isArchiveEntry(entry) {
    return !entry.isDirectory && Boolean(archiveStem(entry.name));
}

function chooseArchiveDestination(initialPath) {
    archiveDestinationDialog.returnValue = '';
    archiveDestinationInput.value = initialPath;
    archiveDestinationInput.setCustomValidity('');
    archiveDestinationDialog.showModal();
    archiveDestinationInput.select();
    return new Promise(resolve => {
        archiveDestinationDialog.addEventListener('close', () => {
            resolve(archiveDestinationDialog.returnValue === 'compress' ? archiveDestinationInput.value : null);
        }, { once: true });
    });
}

archiveDestinationDialog.querySelector('[value="cancel"]').addEventListener('click', () => archiveDestinationDialog.close());
archiveDestinationInput.addEventListener('input', () => archiveDestinationInput.setCustomValidity(''));
archiveDestinationDialog.addEventListener('submit', event => {
    if (event.submitter?.value !== 'compress' || validSessionPath(archiveDestinationInput.value)) return;
    event.preventDefault();
    archiveDestinationInput.setCustomValidity('Enter an absolute folder path.');
    archiveDestinationInput.reportValidity();
});

async function archiveSelected(mode, archiveFormat = zipFormat) {
    const tab = activeTab();
    const entries = tab && selectedSafeEntries(tab);
    if (archiveActions[mode].button.disabled || !entries?.length) return;
    if (mode === 'compress') {
        if (archiveFormat !== zipFormat && (!copySupported || (windowsNetwork() && !zipCompressionSupported))) return;
        let destination = tab.path;
        if (isAggregateLocation(tab.path)) {
            const { path, requestId } = tab;
            const parents = new Set(entries.map(entryParent));
            destination = parents.values().next().value;
            if (parents.size > 1) destination = await chooseArchiveDestination(destination);
            if (!destination || activeTab() !== tab || !ownsRequest(tab, path, requestId)) return;
        }
        beginCopy(tab, entries, { mode, clipboard: null, archiveFormat, destination });
    } else {
        for (const entry of entries) {
            if (waitingTransfers.size >= MAX_WAITING_TRANSFERS) break;
            const destination = isAggregateLocation(tab.path) ? entryParent(entry) : tab.path;
            beginCopy(tab, [entry], { mode, clipboard: null, destination });
        }
    }
}

function selectedSafeEntries(tab) {
    const entries = tab.entries.filter(entry => tab.selected.has(entry.path));
    return entries.length === tab.selected.size && entries.every(entry => !entry.isLossy && validSessionPath(entry.path)) ? entries : null;
}

function ownsRequest(tab, path, requestId) {
    return tabs.includes(tab) && tab.path === path && tab.requestId === requestId;
}

function copySelected(mode = 'copy') {
    const tab = activeTab();
    const entries = tab && selectedSafeEntries(tab);
    if (!entries?.length || (mode === 'move' ? cutButton.disabled : copyButton.disabled)) return;
    clipboardMode = mode;
    copyClipboard = entries.map(entry => ({ path: entry.path, name: entry.name }));
    updateCutMarkers();
    showMessage(`${mode === 'move' ? 'Cut' : 'Copied'} ${copyClipboard.length} item${copyClipboard.length === 1 ? '' : 's'}.`, 'success');
    updateActionButtons();
}

function copySummary(event, session) {
    const { mode } = session;
    const source = session.entries[0];
    const name = source?.displayName || source?.name || source?.path.split(/[\\/]/).at(-1);
    const describeSources = count => count === 1 && session.entries.length === 1 && name
        ? `“${name}”` : itemCount(count);
    const destination = () => `“${breadcrumbPaths(session.path).at(-1)?.label || session.path}”`;

    if (Object.hasOwn(archiveActions, mode)) {
        const { label } = archiveActions[mode];
        const { result } = event;
        if (result?.cancelled || event.cancelled) return `${label} cancelled.`;
        const error = event.message || result?.failures[0]?.message;
        if (error) return `${label} failed: ${error}`;
        if (result?.conflicts.length) return `${label} destination already exists.`;
        const subject = describeSources(session.entries.length);
        const output = event.entries?.[0]?.name || result.completed[0]?.split(/[\\/]/).at(-1);
        if (mode === 'compress') return output ? `Compressed ${subject} into “${output}”` : `Compressed ${subject}`;
        return `Extracted ${subject} to ${output ? `“${output}”` : destination()}`;
    }
    if (event.phase === 'failed') return event.cancelled ? `${mode === 'move' ? 'Move' : 'Copy'} cancelled.` : `${mode === 'move' ? 'Move' : 'Copy'} failed: ${event.message}`;
    if (mode === 'move') {
        const result = event.result;
        if (result.cancelled) return 'Move cancelled; committed destinations and remaining sources retained.';
        if (result.failures.length) return `Move incomplete: ${result.failures[0].message}`;
        if (result.conflicts.length) return `${result.conflicts.length} move conflicts need a choice.`;
        return `Moved ${describeSources(result.completed.length)} to ${destination()}`;
    }
    const result = event.result;
    if (result.cancelled) return `Copy cancelled after completing ${result.completed.length} item${result.completed.length === 1 ? '' : 's'}.`;
    if (result.failures.length) return `Copy incomplete: ${result.failures[0].message}`;
    if (result.conflicts.length) return `${result.conflicts.length} copy conflict${result.conflicts.length === 1 ? ' needs' : 's need'} a choice.`;
    return `Copied ${describeSources(result.completed.length)} to ${destination()}`;
}

function applyConflictChoices(overwriteRemaining) {
    const state = conflictSession;
    if (!state) return;
    if (overwriteRemaining) {
        if (state.nested) {
            for (const file of state.remaining) file.replace = !file.incompatible;
        } else {
            state.chosen.push(...state.remaining.filter(item => !item.incompatible));
        }
    }
    if (!state.nested) {
        const files = state.chosen.flatMap(choice => choice.rename ? [] : choice.merge || []);
        if (files.length) {
            state.nested = true;
            state.remaining = files;
            renderConflictChoices(state);
            return;
        }
    }
    conflictSession = null;
    conflictDialog.close();
    if (!ownsRequest(state.tab, state.ownerPath, state.requestId)) return;
    if (!state.chosen.length && !state.deferred.length) {
        showMessage('Skipped all conflicts.', 'success');
        updateActionButtons();
        return;
    }
    const entries = state.archiveEntries || [...state.deferred, ...state.chosen.map(choice => ({ path: choice.source }))];
    beginCopy(state.tab, entries, {
        overwrites: state.chosen, mode: state.mode, archiveFormat: state.archiveFormat, destination: state.path, clipboard: state.clipboard
    });
}

const conflictDetails = new IntersectionObserver(records => {
    for (const { isIntersecting, target } of records) {
        if (!isIntersecting) continue;
        conflictDetails.unobserve(target);
        if (target.isConnected) target.loadDetails();
    }
}, { root: conflictList });

function conflictItem(label, path, entry, readProperties = false) {
    const item = document.createElement('div');
    item.className = 'tauri-conflict-item';
    const icon = document.createElement('i');
    icon.className = 'bi bi-file-earmark';
    icon.setAttribute('aria-hidden', 'true');
    const text = document.createElement('div');
    const heading = document.createElement('strong');
    heading.textContent = label;
    const name = document.createElement('div');
    name.textContent = path.split(/[\\/]/).at(-1) || path;
    name.title = path;
    const details = document.createElement('small');
    text.append(heading, name, details);
    item.append(icon, text);

    const showDetails = metadata => {
        if (!metadata) return;
        icon.classList.toggle('bi-folder', Boolean(metadata.isDirectory));
        icon.classList.toggle('bi-file-earmark', !metadata.isDirectory);
        const size = !metadata.isDirectory && Number.isFinite(metadata.size) ? formatSize(metadata.size) : '';
        const modified = metadata.mtime ? `Modified ${formatModified(metadata.mtime)}` : '';
        details.textContent = [size, modified].filter(Boolean).join(' · ');
    };
    showDetails(entry);
    if (readProperties && entry?.mtime == null) {
        item.loadDetails = () => invoke('entry_properties', { path }).then(showDetails, () => {});
        conflictDetails.observe(item);
    }
    return item;
}

function showCopyConflicts(session, conflicts, warning, deferredSources = []) {
    const { mode, tab, path, ownerPath, requestId, clipboard } = session;
    const archiveEntries = Object.hasOwn(archiveActions, mode) ? session.entries : null;
    const deferred = deferredSources.map(path => ({ path }));
    const incoming = new Map(session.entries.map(entry => [entry.path, entry]));
    conflictSession = {
        mode, tab, path, ownerPath, requestId, clipboard, warning, archiveEntries, deferred, incoming,
        archiveFormat: session.archiveFormat, remaining: [...conflicts], chosen: [], nested: false
    };
    renderConflictChoices(conflictSession);
    conflictDialog.showModal();
    document.querySelector('.tauri-conflict-cancel').focus();
    updateActionButtons();
}

function renderConflictChoices(state) {
    const { path, mode, archiveEntries, incoming, remaining: conflicts, nested } = state;
    const folderCount = conflicts.filter(item => Array.isArray(item.merge)).length;
    const allFolders = folderCount === conflicts.length;
    const single = conflicts.length === 1;
    const title = conflictDialog.querySelector('h2');
    title.textContent = archiveEntries ? `${archiveActions[mode].label} conflict`
        : nested ? 'Files with the same name'
        : allFolders ? single ? 'Merge folders?' : 'Merge folders'
        : mode === 'move' ? 'Move conflicts' : 'Copy conflicts';
    document.querySelector('#tauri-conflict-description').textContent = conflicts.every(item => item.incompatible)
        ? nested ? 'These items will be kept because their types differ.' : 'Keep the existing item or rename the incoming item.'
        : folderCount
        ? 'Merge combines the folders and keeps existing items. You’ll choose what to do with matching files next.'
        : nested && mode === 'move'
            ? 'Overwrite replaces the existing file. Keeping any match leaves all move sources in place.'
            : 'Keep leaves the existing item unchanged. Overwrite replaces it with the incoming file.';
    conflictDetails.disconnect();
    conflictList.replaceChildren();
    conflictList.scrollTop = 0;
    const existing = new Map();
    for (const openTab of tabs) {
        if (openTab.path !== path) continue;
        for (const entry of openTab.entries) existing.set(entry.path, entry);
    }
    const canOverwrite = !tabs.some(tab => tab.path === path && tab.status === 'ready'
        && tab.filesystemCapabilities?.overwrite === false);
    conflictDialog.querySelector('.tauri-conflict-skip').hidden = single;
    const bulk = conflictDialog.querySelector('.tauri-conflict-overwrite');
    bulk.textContent = allFolders ? 'Merge All' : 'Overwrite All';
    bulk.hidden = single || !canOverwrite || (folderCount > 0 && !allFolders) || conflicts.some(item => item.incompatible);
    for (const choice of conflicts) {
        const row = document.createElement('div');
        row.className = 'tauri-conflict-row';
        const description = document.createElement('p');
        const merge = Array.isArray(choice.merge);
        description.textContent = choice.incompatible ? `${choice.destination} — A file and a folder share this name. Overwrite is unavailable.` : choice.destination;
        const comparison = document.createElement('div');
        comparison.className = 'tauri-conflict-comparison';
        comparison.append(
            conflictItem('Existing item', choice.destination, existing.get(choice.destination) || (merge ? { isDirectory: true } : null), true),
            archiveEntries
                ? conflictItem('New output', choice.destination)
                : conflictItem(choice.incompatible ? 'Incoming item' : merge ? 'Merge with' : 'Replace with', choice.source, incoming.get(choice.source) || (merge ? { isDirectory: true } : null), true)
        );
        const actions = document.createElement('div');
        actions.className = 'tauri-delete-actions';
        const labels = ['Keep'];
        if (!nested && !archiveEntries) labels.push('Rename');
        if (canOverwrite && !choice.incompatible) labels.push(merge ? 'Merge' : 'Overwrite');
        for (const label of labels) {
            const button = document.createElement('button');
            button.type = 'button';
            button.className = 'col_context_menu_item';
            button.textContent = label;
            button.addEventListener('click', () => {
                if (conflictSession !== state) return;
                if (label === 'Rename') {
                    let input = row.querySelector('input');
                    if (!input) {
                        input = document.createElement('input');
                        input.setAttribute('aria-label', 'New destination name');
                        input.value = choice.destination.split(/[\\/]/).at(-1);
                        input.required = true;
                        input.addEventListener('input', () => input.setCustomValidity(''));
                        input.addEventListener('keydown', event => {
                            if (event.key === 'Enter') {
                                event.preventDefault();
                                button.click();
                            }
                        });
                        actions.prepend(input);
                        input.focus();
                        input.select();
                        return;
                    }
                    const name = input.value;
                    if (name === '.' || name === '..' || name.includes('/') || (navigator.platform.startsWith('Win') && name.includes('\\')) || name === choice.destination.split(/[\\/]/).at(-1)) {
                        input.setCustomValidity('Choose a different file or folder name.');
                    }
                    if (!input.reportValidity()) return;
                    choice.rename = name;
                }
                if (nested) choice.replace = label === 'Overwrite';
                else if (label !== 'Keep') state.chosen.push(choice);
                state.remaining = state.remaining.filter(item => item !== choice);
                row.remove();
                if (!state.remaining.length) applyConflictChoices(false);
                else conflictList.querySelector('button')?.focus();
            });
            actions.append(button);
        }
        row.append(description, comparison, actions);
        conflictList.append(row);
    }
    if (nested) conflictDialog.querySelector('.tauri-conflict-cancel').focus();
}

function patchTransferEntries(tab, removed, entries = [], unreadable = [], {
    failures, preserveStatus = false, searchPage = false, movedParents
} = {}) {
    if (tab.search && !searchPage) {
        patchTransferEntries(tab.search.base, removed, entries, unreadable, { failures, movedParents });
        const shown = new Set(tab.entries.map(entry => entry.path));
        entries = entries.filter(entry => shown.has(entry.path));
        unreadable = unreadable.filter(path => shown.has(path));
        failures = undefined;
    }
    const changed = new Map(entries.map(entry => [entry.path, entry]));
    const replacements = new Set([...changed.keys(), ...unreadable]);
    // Replacing the source folder entry drops its cached size and schedules a fresh scan.
    if (movedParents?.size) {
        const folders = tab.entries.filter(entry => entry.isDirectory && movedParents.has(devicePathKey(entry.path))
            && !removed.has(entry.path) && !replacements.has(entry.path));
        for (const folder of folders) replacements.add(folder.path);
        entries = entries.concat(folders);
    }
    const failuresChanged = failures && JSON.stringify(failures) !== JSON.stringify(tab.failures);
    if (!removed.size && !replacements.size && !failuresChanged) return;
    const previous = tab.visiblePaths;
    const focusedIndex = previous.indexOf(tab.focusedPath);
    const missing = new Set([...removed, ...unreadable]);
    const unaffected = tab.entries.filter(entry => !missing.has(entry.path) && !replacements.has(entry.path));
    if (!entries.length && unaffected.length === tab.entries.length && !unreadable.length && !failuresChanged) return;
    const generation = ++previewGeneration;
    tab.entries = unaffected.concat(entries.map(entry => ({ ...entry, previewGeneration: generation })));
    tab.failures = failures || tab.failures.filter(failure => !missing.has(failure.path) && !replacements.has(failure.path));
    tab.failures.push(...unreadable.map(path => ({ path, message: 'Could not read updated entry' })));
    for (const path of missing) {
        if (!changed.has(path)) tab.selected.delete(path);
    }
    if (missing.has(tab.selectionAnchor) && !changed.has(tab.selectionAnchor)) tab.selectionAnchor = null;
    if (missing.has(tab.focusedPath) && !changed.has(tab.focusedPath)) {
        const visible = previous.filter(path => !missing.has(path) || changed.has(path));
        tab.focusedPath = visible[Math.min(focusedIndex, visible.length - 1)] || null;
    }
    if (activeTab() === tab) {
        tab.scrollTop = main.scrollTop;
        renderActiveTab({ reuseEntries: new Set(unaffected.map(entry => entry.path)), preserveStatus, keepFileMenu: searchPage });
    }
}

function applyWatchedListing(tab, listing, renames, location = tab.path) {
    if (tab.search) {
        applyWatchedListing(tab.search.base, listing, renames, location);
        return;
    }
    if (!Array.isArray(listing?.entries) || !Array.isArray(listing.failures)) return;
    const groupByPath = entries => {
        const groups = new Map();
        for (const entry of entries) {
            if (!groups.has(entry.path)) groups.set(entry.path, []);
            groups.get(entry.path).push(entry);
        }
        return groups;
    };
    const incoming = groupByPath(listing.entries);
    const previous = groupByPath(tab.entries);
    const failures = new Set(listing.failures.map(failure => failure.path));
    // A provider enumeration can stop partway through. Missing items are ambiguous in it.
    const incomplete = providerURL(location) && failures.size > 0;
    const removed = new Set(incomplete ? [] : [...previous.keys()]
        .filter(path => !incoming.has(path) && !failures.has(path)));
    const updated = [];
    for (const [path, entries] of incoming) {
        const before = previous.get(path);
        if (!before || before.length !== entries.length || entries.some((entry, index) =>
            Object.entries(entry).some(([key, value]) => value !== before[index][key]
                && JSON.stringify(value) !== JSON.stringify(before[index][key])))) {
            updated.push(...entries);
        }
    }
    const moved = new Map(renames.filter(pair => Array.isArray(pair) && pair.length === 2));
    for (const from of removed) {
        let to = moved.get(from);
        const seen = new Set([from]);
        while (to && !incoming.has(to) && !seen.has(to)) {
            seen.add(to);
            to = moved.get(to);
        }
        if (!incoming.has(to)) continue;
        if (tab.selected.delete(from)) tab.selected.add(to);
        if (tab.selectionAnchor === from) tab.selectionAnchor = to;
        if (tab.focusedPath === from) tab.focusedPath = to;
    }
    patchTransferEntries(tab, removed, updated, [], {
        failures: listing.failures,
        preserveStatus: message.textContent !== listingMessage(tab)
    });
}

function pathWasRemoved(path, removed) {
    for (let key = devicePathKey(path); key;) {
        if (removed.has(key)) return true;
        key = key.slice(0, Math.max(0, key.lastIndexOf('/')));
    }
    return false;
}

function removedListingPaths(tab, removed) {
    if (!removed.size || !isAggregateLocation(tab.path)) return removed;
    const roots = new Set([...removed].map(devicePathKey));
    return new Set(tab.entries.filter(entry => pathWasRemoved(entry.path, roots)).map(entry => entry.path));
}

function invalidateRemovedLocations(removed) {
    if (!removed.size) return;
    const roots = [...removed].map(devicePathKey);
    for (const tab of tabs) {
        const location = devicePathKey(tab.path);
        if (!roots.some(root => location === root || location.startsWith(`${root}/`))) continue;
        tab.requestId++;
        tab.status = 'error';
        tab.error = 'This folder was moved or deleted.';
        tab.navigationFallback = null;
        tab.entries = [];
        tab.visiblePaths = [];
        tab.selected.clear();
        tab.selectionAnchor = null;
        tab.focusedPath = null;
        tab.renderedView = null;
        if (activeTab() === tab) renderActiveTab();
    }
}

function finishCopy(session, event) {
    if (session.finished) return;
    unmountOperationProgress(session);
    const removed = new Set(event.result?.movedSources || []);
    if (session.mode === 'move') {
        const moved = new Set([...removed, ...(event.result?.reviewSources || [])]);
        if (copyClipboard === session.clipboard) copyClipboard = copyClipboard.filter(entry => !moved.has(entry.path));
        updateCutMarkers();
    }
    updateActionButtons();
    const recovery = event.result?.recovery || [];
    const review = event.result?.reviewSources?.length ? ' Partially cleaned sources were removed from the cut clipboard; review both locations before another move.' : '';
    const summary = `${copySummary(event, session)}${review}${recovery.length ? ` ${recovery.join(' ')}` : ''}`;
    if (event.phase === 'finished') {
        const entries = event.entries || [];
        if (entries.length || event.entryFailures?.length || event.result?.completed?.length
            || removed.size || event.result?.reviewSources?.length) {
            refreshTransferSpace(session.path, removed, event.result?.reviewSources);
        }
        const movedParents = new Set();
        for (const path of removed) {
            const key = devicePathKey(path);
            movedParents.add(key.slice(0, key.lastIndexOf('/')));
        }
        for (const tab of tabs) {
            if (tab.status !== 'ready') continue;
            const destination = tab.path === session.path || (Object.hasOwn(archiveActions, session.mode)
                && isAggregateLocation(session.ownerPath) && tab === session.tab
                && ownsRequest(tab, session.ownerPath, session.requestId));
            patchTransferEntries(tab, removedListingPaths(tab, removed), destination ? entries : [], destination ? event.entryFailures : [], { movedParents });
        }
        invalidateRemovedLocations(new Set([...removed].filter(path => !entries.some(entry => entry.path === path))));
    }
    const result = event.result;
    const cancelled = result?.cancelled || event.cancelled;
    const state = result?.failures.length || recovery.length || review || event.entryFailures?.length || (!result && !cancelled) ? 'error'
        : cancelled ? 'notice' : result?.conflicts.length ? 'warning' : 'success';
    if (activeTab() === session.tab && ownsRequest(session.tab, session.ownerPath, session.requestId)) {
        showMessage(summary, state);
        if (result?.conflicts.length && !result.cancelled) {
            pendingCopyConflicts.push({ session, conflicts: result.conflicts, deferredSources: result.deferredSources, warning: state === 'warning' ? summary : null });
            showNextCopyConflicts();
        }
    } else if (session.background && (!result || result.failures.length || result.conflicts.length || review)) {
        showMessage(`${session.path} — ${summary}`, state);
    }
}

function showNextCopyConflicts() {
    if (renameSession || document.querySelector('dialog[open]')) return;
    while (pendingCopyConflicts.length) {
        const { session, conflicts, warning, deferredSources } = pendingCopyConflicts.shift();
        if (activeTab() === session.tab && ownsRequest(session.tab, session.ownerPath, session.requestId)) {
            showCopyConflicts(session, conflicts, warning, deferredSources);
            break;
        }
    }
}

function setCopyProgress(session, event) {
    if (session.finished) return;
    watchFilesystemProgress(session);
    const { bar: progressBar, status: progressStatus } = session.progress;
    if (event.phase === 'copying' && !session.cancelRequested) {
        const action = archiveActions[session.mode]?.progress || (session.mode === 'move' ? 'Moving' : 'Copying');
        if (event.totalBytes > 0) {
            progressBar.max = event.totalBytes;
            progressBar.value = Math.min(event.bytes, event.totalBytes);
            const stage = event.bytes >= event.totalBytes ? 'Finishing' : action;
            progressStatus.textContent = `${stage}: ${formatSize(progressBar.value)} of ${formatSize(event.totalBytes)}`;
        } else if (event.totalEntries > 0) {
            progressBar.max = event.totalEntries;
            progressBar.value = Math.min(event.count, event.totalEntries);
            progressStatus.textContent = `${action}: ${progressBar.value} of ${event.totalEntries} items`;
        } else {
            const copied = event.bytes > 0 ? `, ${formatSize(event.bytes)} written` : '';
            progressStatus.textContent = `${action}: ${event.count} items${copied}`;
        }
    } else if (event.phase === 'finalizing' && !session.cancelRequested) {
        progressStatus.textContent = event.smb ? 'Finalizing on SMB…' : 'Finalizing archive…';
    } else if (event.phase === 'finished' || event.phase === 'failed') {
        finishCopy(session, event);
    }
}

function pasteCopied() {
    const tab = activeTab();
    if (!tab || pasteButton.disabled || !copyClipboard.length) return;
    return beginCopy(tab, copyClipboard);
}

function beginCopy(tab, entries, {
    overwrites = [], mode = clipboardMode, destination = tab.path, clipboard = copyClipboard, archiveFormat = zipFormat
} = {}) {
    const session = {
        mode,
        clipboard,
        tab,
        path: destination,
        ownerPath: tab.path,
        requestId: tab.requestId,
        entries: entries.map(entry => ({ ...entry })),
        overwrites,
        background: Boolean(activeOperations.size),
        archiveFormat,
        paths: operationPaths(entries, mode, destination, archiveFormat),
        id: null,
        cancelRequested: false,
        finished: false
    };
    for (const choice of overwrites) {
        if (choice.rename) session.paths.writes.add(devicePathKey(destination + '/' + choice.rename));
    }
    if (activeOperations.size >= MAX_ACTIVE_OPERATIONS || operationConflicts(session.paths)) {
        waitToTransfer(session);
        return;
    }
    void runCopy(session);
}

function transferLabel(session) {
    const label = archiveActions[session.mode]?.label || (session.mode === 'move' ? 'Move' : 'Copy');
    return `${label} to ${session.path}`;
}

function waitToTransfer(session, release = null) {
    clearTimeout(session.filesystemTimer);
    waitingTransfers.add(session);
    session.waitForRelease = release;
    if (!session.row) {
        mountOperationProgress(session, transferLabel(session), 'Waiting for another operation…', true, true);
    } else {
        activeOperations.delete(session);
        session.progress.bar.hidden = true;
        session.progress.status.textContent = 'Waiting for another operation…';
        updateActionButtons();
    }
}

function startWaitingTransfers() {
    if (conflictDialog.open) return;
    for (const session of waitingTransfers) {
        if (activeOperations.size >= MAX_ACTIVE_OPERATIONS) break;
        if (session.waitForRelease === operationReleases || operationConflicts(session.paths)) continue;
        waitingTransfers.delete(session);
        void runCopy(session);
    }
}

async function runCopy(session) {
    const { mode, overwrites } = session;
    const action = archiveActions[mode]?.label.toLowerCase() || mode;
    const status = archiveActions[mode] ? 'Preparing archive…' : `Preparing ${action}...`;
    if (session.row) {
        if (message.dataset.state === 'success') showMessage('');
        session.progress.status.textContent = status;
        session.progress.bar.value = 0;
        session.progress.bar.hidden = false;
        activeOperations.add(session);
        watchFilesystemProgress(session);
        updateActionButtons();
    } else {
        mountOperationProgress(session, transferLabel(session), status, true);
    }
    const release = operationReleases;
    try {
        const progress = window.sfmBridge.channel(value => setCopyProgress(session, value));
        const id = await invoke('start_copy', {
            sources: session.entries.map(entry => entry.path), destination: session.path, overwrites, moveSources: mode === 'move',
            ...(Object.hasOwn(archiveActions, mode) ? { archive: mode === 'compress' ? session.archiveFormat.request : mode } : {}), progress
        });
        if (session.finished) return;
        session.id = id;
        if (session.cancelRequested) {
            session.cancelRequested = false;
            await cancelOperation(session);
        }
    } catch (error) {
        const message = error?.message || String(error);
        const busy = message === 'A file operation already uses an overlapping path'
            || message === 'Four file operations are already running';
        if (busy && !session.cancelRequested && waitingTransfers.size < MAX_WAITING_TRANSFERS
            && (activeOperations.size > 1 || release !== operationReleases)) {
            waitToTransfer(session, release);
            queueMicrotask(startWaitingTransfers);
            return;
        }
        finishCopy(session, { phase: 'failed', message, cancelled: session.cancelRequested });
    }
}

function breadcrumbPaths(path) {
    if (isAggregateLocation(path) || isUtilityLocation(path)) return [{ path, label: path }];
    const uri = providerURL(path);
    if (uri) {
        const authority = `${uri.protocol}//${uri.username ? `${uri.username}@` : ''}${uri.host}`;
        const root = devices.filter(device => device.mounted && providerURL(device.rootPath || device.path))
            .map(device => ({ path: devicePathKey(device.rootPath || device.path), label: deviceDisplayName(device) }))
            .filter(root => path === root.path || path.startsWith(`${root.path}/`))
            .sort((left, right) => right.path.length - left.path.length)[0] || { path: authority, label: uri.host };
        let parent = root.path;
        return [root, ...path.slice(parent.length).split('/').filter(Boolean).map(part => {
            parent += `/${part}`;
            let label = part;
            try { label = decodeURIComponent(part); } catch {}
            return { path: parent, label };
        })];
    }
    const drive = path.match(/^[A-Za-z]:[\\/]/)?.[0];
    const share = path.match(/^\\\\[^\\/]+[\\/][^\\/]+/)?.[0];
    const windows = Boolean(drive || share);
    const separator = windows ? '\\' : '/';
    const trailing = windows ? /[\\/]+$/ : /\/+$/;
    const split = windows ? /[\\/]+/ : /\/+/;
    const canonical = value => windows ? value.replaceAll('/', '\\').toLowerCase() : value;
    const home = homePath.replace(trailing, '');
    const root = drive || share || '/';
    const withoutTrailing = path.replace(trailing, '');
    const underHome = home && (canonical(withoutTrailing) === canonical(home)
        || canonical(path).startsWith(canonical(home) + separator));
    const prefix = underHome ? home : root;
    const mountLabels = new Map(devices.filter(device => device.mounted && device.name)
        .map(device => [device.rootPath || device.path, deviceDisplayName(device)])
        .filter(([mount]) => validSessionPath(mount))
        .map(([mount, name]) => [devicePathKey(mount), name]));
    const prefixKey = devicePathKey(prefix);
    const prefixLabel = windows && prefixKey !== devicePathKey(filesystemPath || '')
        ? deviceLabels.get(prefixKey) || mountLabels.get(prefixKey) || prefix
        : windows ? prefix : 'File System';
    const crumbs = [{ path: prefix, label: underHome ? 'Home' : prefixLabel }];
    let accumulated = prefix;
    for (const part of path.slice(prefix.length).split(split).filter(Boolean)) {
        accumulated += accumulated.endsWith(separator) || (windows && accumulated.endsWith('/'))
            ? part : separator + part;
        const key = devicePathKey(accumulated);
        crumbs.push({ path: accumulated, label: deviceLabels.get(key) || mountLabels.get(key) || part });
    }
    return crumbs;
}

function renderBreadcrumbs(path) {
    breadcrumbs.replaceChildren();
    for (const crumb of breadcrumbPaths(path)) {
        const button = document.createElement('button');
        button.className = 'tauri-crumb';
        button.type = 'button';
        button.textContent = crumb.label;
        button.title = crumb.path;
        button.addEventListener('click', event => {
            if (event.ctrlKey || event.metaKey) createTab(crumb.path);
            else if (crumb.path !== activeTab()?.path) navigate(crumb.path);
        });
        breadcrumbs.append(button);
    }
    const edit = document.createElement('button');
    edit.className = 'tauri-edit-location';
    edit.type = 'button';
    edit.title = 'Edit location (Ctrl+L)';
    edit.setAttribute('aria-label', 'Edit location');
    edit.addEventListener('click', showLocationInput);
    breadcrumbs.append(edit);
    breadcrumbs.scrollLeft = breadcrumbs.scrollWidth;
}

function appendSidebarPlace(container, { label, path, icon, hint, mount, activate, actions = [] }) {
    const button = document.createElement('button');
    button.className = 'tauri-place';
    button.type = 'button';
    button.title = path || hint || 'Not available yet';
    button.setAttribute('aria-label', label);
    if (mount) actions.unshift(['Mount', () => mount({})]);
    if (actions.length) sidebarPlaceActions.set(button, actions);
    button.disabled = !path && !actions.length;
    button.setAttribute('aria-current', path && activeTab()?.path === path ? 'page' : 'false');
    const glyph = typeof icon === 'string' ? document.createElement('i') : icon;
    if (typeof icon === 'string') {
        glyph.className = `bi ${icon}`;
        glyph.setAttribute('aria-hidden', 'true');
    }
    glyph.title = label;
    const text = document.createElement('span');
    text.className = 'tauri-place-label';
    text.textContent = label;
    button.append(glyph, text);
    if (path) {
        button.dataset.path = path;
        button.addEventListener('click', activate || (event => {
            if (event.ctrlKey || event.metaKey) createTab(path);
            else navigate(path);
        }));
    } else if (mount) {
        button.addEventListener('click', mount);
    } else if (actions.length) {
        button.setAttribute('aria-haspopup', 'menu');
        button.addEventListener('click', () => {
            const bounds = button.getBoundingClientRect();
            openFileMenu(button, bounds.left, bounds.bottom);
        });
    }
    container.append(button);
    return button;
}

function attachDeviceSpace(place, path, id) {
    const probe = deviceSpaceProbes.get(path);
    if (!probe) return;
    const label = place.querySelector('.tauri-place-label');
    const detail = document.createElement('span');
    detail.className = 'tauri-device-space';
    detail.hidden = true;
    detail.id = id;
    const bar = document.createElement('progress');
    bar.className = 'tauri-device-usage';
    bar.max = 100;
    bar.setAttribute('aria-hidden', 'true');

    place.setAttribute('aria-describedby', id);
    place.querySelector('.tauri-device-space')?.remove();
    label.append(detail);
    place.querySelector('.tauri-device-usage')?.remove();
    label.after(bar);
    probe.place = place;
    probe.path = path;
    probe.detail = detail;
    probe.bar = bar;
    renderDeviceSpace(probe);
}

function renderDeviceSpace({ place, path, detail, bar, summary, usedPercent }) {
    detail.textContent = summary;
    bar.hidden = usedPercent === undefined;
    place.title = bar.hidden ? path : `${path}\n${summary}`;
    if (bar.hidden) return;

    bar.value = usedPercent;
    bar.dataset.level = usedPercent <= 70 ? 'normal' : usedPercent <= 80 ? 'warning' : 'critical';
}

function renderDevices() {
    const section = sidebar.querySelector('.tauri-device-list');
    const remote = sidebar.querySelector('.tauri-remote-list');
    if (!section || !remote) return;
    if (fileMenuContext && [section, remote].some(list => list.contains(fileMenuContext.card))) closeFileMenu(false);
    section.replaceChildren();
    remote.replaceChildren();
    attachDeviceSpace(sidebar.querySelector('.tauri-filesystem-place'), filesystemPath, 'tauri-filesystem-space');
    const seen = new Set([filesystemPath]);
    const icons = { phone: 'bi-phone', network: 'bi-hdd-network', disk: 'bi-hdd' };
    for (const device of devices) {
        const path = validBrowsePath(device.path) ? device.path : null;
        if (path && seen.has(path)) continue;
        if (path) seen.add(path);
        const name = deviceDisplayName(device) || 'Unnamed device';
        const mounting = deviceMount && deviceMount.id === device.mountId;
        const available = !deviceMount && !deviceUnmount;
        const action = device.kind === 'network' ? 'Unmount' : 'Eject';
        const id = (action === 'Eject' && device.ejectId) || (device.mounted && device.unmountId);
        const remove = () => void unmountSidebarDevice(device, action);
        const actions = available && id ? [[action, remove]] : [];
        if (available && device.kind === 'disk' && device.formatId) {
            actions.push(['Format…', () => void invoke('format_device', { id: device.formatId }).catch(error => {
                showMessage(`Could not open the formatter for ${name}: ${error?.message || String(error)}`, 'error');
            })]);
        }
        const row = document.createElement('div');
        row.className = 'tauri-device-row';
        const place = appendSidebarPlace(row, {
            label: mounting ? `${name} (mounting…)` : name, path,
            icon: icons[device.kind] || icons.disk,
            hint: device.mounted ? 'No filesystem path is available' : device.mountId ? 'Mount device' : 'Not mounted',
            mount: !device.mounted && device.mountId && available
                ? event => void mountSidebarDevice(device, event.ctrlKey || event.metaKey) : null,
            actions
        });
        attachDeviceSpace(place, path, `tauri-device-space-${seen.size}`);
        if (id) {
            const button = document.createElement('button');
            button.className = 'tauri-device-unmount';
            button.type = 'button';
            button.disabled = Boolean(deviceMount || deviceUnmount);
            button.title = deviceUnmount?.id === id && deviceUnmount.action === action
                ? `${action}ing ${name}…` : `${action} ${name}`;
            button.setAttribute('aria-label', button.title);
            const glyph = document.createElement('i');
            glyph.className = 'bi bi-eject-fill';
            glyph.setAttribute('aria-hidden', 'true');
            button.append(glyph);
            button.addEventListener('click', remove);
            row.append(button);
        }
        (device.kind === 'network' ? remote : section).append(row);
    }
    for (const address of readNetworkProfiles().keys()) {
        const endpoint = savedNetworkEndpoint(address);
        if (!endpoint || mountedNetworkDevices(endpoint).length) continue;
        const label = `${endpoint.host}${endpoint.pathname}`;
        const pending = pendingSavedConnections.has(address);
        appendSidebarPlace(remote, {
            label: `${label} (${pending ? 'connecting…' : 'unmounted'})`,
            icon: 'bi-hdd-network',
            hint: pending ? 'Connecting…' : 'Connect to saved share',
            mount: pending ? null : async event => {
                const owner = activeTab();
                const requestId = owner?.requestId;
                const newTab = event.ctrlKey || event.metaKey;
                showMessage(`Connecting to ${label}…`, 'pending');
                try {
                    const path = await connectSavedProfile(address);
                    if (activeTab() !== owner || owner?.requestId !== requestId) return;
                    if (newTab) createTab(path);
                    else navigate(path);
                } catch (error) {
                    if (activeTab() === owner && owner?.requestId === requestId) {
                        showMessage(`Could not connect to ${label}: ${error?.message || String(error)}`, 'error');
                    }
                }
            }
        });
    }
    if (!section.children.length) {
        const status = document.createElement('p');
        status.className = 'tauri-device-status';
        status.classList.toggle('tauri-loading', deviceStatus === 'Loading devices…');
        status.textContent = deviceStatus;
        section.append(status);
    }
}

async function mountDeviceWithRetry(device, stillCurrent) {
    const delays = [300, 700, 1500, 2500];
    for (let attempt = 0; ; attempt++) {
        try {
            return await invoke('mount_device', { id: device.mountId });
        } catch (error) {
            const transient = device.kind === 'phone' && /unable to open mtp device/i.test(error?.message || String(error));
            if (!transient || attempt >= delays.length) throw error;
            await new Promise(resolve => setTimeout(resolve, delays[attempt]));
            if (!stillCurrent()) return null;
        }
    }
}

async function mountSidebarDevice(device, inNewTab) {
    const tab = activeTab();
    if (deviceMount || deviceUnmount || !tab) return;
    const { path, requestId } = tab;
    const ownsView = () => activeTab() === tab && ownsRequest(tab, path, requestId);
    deviceMount = { id: device.mountId };
    showMessage(`Mounting ${device.name}…`, 'pending');
    renderDevices();
    try {
        const mountedPath = await mountDeviceWithRetry(device, ownsView);
        if (mountedPath === null) return;
        if (!validSessionPath(mountedPath)) throw new Error('The device has no filesystem path.');
        if (ownsView()) {
            if (inNewTab) createTab(mountedPath);
            else navigate(mountedPath);
        }
    } catch (error) {
        if (ownsView()) {
            showMessage(`Could not mount ${device.name}: ${error?.message || String(error)}`, 'error');
        }
    } finally {
        deviceMount = null;
        renderDevices();
        scheduleDeviceRefresh();
    }
}

async function unmountSidebarDevice(device, action = 'Unmount') {
    if (deviceMount || deviceUnmount) return;
    const eject = action === 'Eject' && Boolean(device.ejectId);
    const id = eject ? device.ejectId : device.unmountId;
    deviceUnmount = { id, action };
    showMessage(`${action}ing ${device.name}…`, 'pending');
    renderDevices();
    try {
        await invoke(eject ? 'eject_device' : 'unmount_device', { id });
        showMessage(`${action}ed ${device.name}.`, 'success');
    } catch (error) {
        showMessage(`Could not ${action.toLowerCase()} ${device.name}: ${error?.message || String(error)}`, 'error');
    } finally {
        deviceUnmount = null;
        renderDevices();
        scheduleDeviceRefresh();
    }
}

function dashboardDisks() {
    return new Map([
        [homePath, 'Home'],
        [filesystemPath, 'File System'],
        ...devices.filter(device => device.mounted && device.path !== homePath && device.path !== filesystemPath)
            .map(device => [device.path, deviceDisplayName(device) || device.path])
    ].filter(([path]) => validSessionPath(path)));
}

let navigationDiskPath = null;

function currentDiskPath() {
    const tab = activeTab();
    if (!validSessionPath(tab?.path) || !['loading', 'ready'].includes(tab.status)) return null;
    return diskForLocation(tab.path, dashboardDisks().keys());
}

function diskForLocation(locationPath, paths) {
    const location = devicePathKey(locationPath);
    let target = null;
    let longest = -1;
    for (const path of paths) {
        const root = devicePathKey(path);
        if (root.length > longest && (location === root || location.startsWith(`${root}/`))) {
            target = path;
            longest = root.length;
        }
    }
    return target;
}

function refreshTransferSpace(destination, removed, review = []) {
    const disks = [...deviceSpaceProbes.keys()];
    const affected = new Set([diskForLocation(destination, disks)]);
    for (const source of removed) affected.add(diskForLocation(source, disks));
    for (const source of review) affected.add(diskForLocation(source, disks));
    // Home may share its filesystem with the root sidebar entry.
    if (affected.has(homePath)) affected.add(filesystemPath);
    if (affected.has(filesystemPath)) affected.add(homePath);
    for (const path of affected) {
        const probe = deviceSpaceProbes.get(path);
        if (!probe) continue;
        // A pending reading may predate the write. Coalesce changes into one follow-up.
        if (probe.state === 'pending') probe.refreshPending = true;
        else probe.state = 'queued';
    }
    runDeviceSpaceProbes();
}

function renderNavigationDiskSpace() {
    const probe = deviceSpaceProbes.get(navigationDiskPath);
    navigationDiskSpace.hidden = !probe;
    const capacity = probe?.capacity;
    const values = capacity ? [
        `Disk Space: ${formatSize(capacity.total)}`,
        `Used Space: ${formatSize(capacity.total - capacity.available)}`,
        `Available: ${formatSize(capacity.available)}`
    ] : [probe?.summary || '', '', ''];
    for (const [index, label] of [...navigationDiskSpace.children].entries()) {
        if (label.textContent !== values[index]) label.textContent = values[index];
        label.hidden = !values[index];
    }
}

function reconcileDeviceSpaceProbes() {
    const paths = new Set();
    const now = Date.now();
    navigationDiskPath = currentDiskPath();
    const targets = [...devices, { name: 'File System', path: filesystemPath, mounted: true }];
    if (navigationDiskPath === homePath || tabs.some(tab => tab.path === DASHBOARD_LOCATION)) {
        targets.push({ name: 'Home', path: homePath, mounted: true });
    }
    for (const device of targets) {
        const path = device.path;
        if (!device.mounted || !validSessionPath(path) || paths.has(path)) continue;
        paths.add(path);
        const identity = JSON.stringify([device.name, device.kind, device.rootPath, device.unmountId]);
        const previous = deviceSpaceProbes.get(path);
        if (previous?.identity !== identity) {
            deviceSpaceProbes.set(path, { identity, state: 'queued', summary: 'Checking disk space…' });
        } else if (previous.state === 'done' && now >= previous.retryAt) {
            previous.state = 'queued';
        }
    }
    for (const path of deviceSpaceProbes.keys()) {
        if (!paths.has(path)) deviceSpaceProbes.delete(path);
    }
    renderDashboardDisks();
    renderNavigationDiskSpace();
    runDeviceSpaceProbes();
}

function runDeviceSpaceProbes() {
    for (const [path, probe] of deviceSpaceProbes) {
        if (activeDeviceSpaceProbes >= 4) return;
        if (probe.state !== 'queued') continue;
        probe.state = 'pending';
        activeDeviceSpaceProbes++;
        void updateDeviceSpace(path, probe);
    }
}

async function updateDeviceSpace(path, probe) {
    let summary = 'Disk space unavailable';
    let usedPercent;
    let capacity;
    try {
        const space = await invoke('device_disk_space', { path });
        if (Number.isFinite(space?.total) && space.total > 0
            && Number.isFinite(space.available) && space.available >= 0 && space.available <= space.total) {
            capacity = space;
            usedPercent = ((space.total - space.available) / space.total) * 100;
            summary = `${formatSize(space.available)} free of ${formatSize(space.total)}`;
        }
    } catch {
        // Device discovery and navigation still work when a provider cannot report capacity.
    } finally {
        if (deviceSpaceProbes.get(path) === probe && probe.refreshPending) {
            probe.refreshPending = false;
            probe.state = 'queued';
        } else if (deviceSpaceProbes.get(path) === probe) {
            probe.state = 'done';
            probe.retryAt = Date.now() + deviceSpaceRetryMs;
            // Keep the last good reading visible if a transient refresh fails.
            if (capacity) {
                probe.summary = summary;
                probe.usedPercent = usedPercent;
                probe.capacity = capacity;
            } else if (!probe.capacity) {
                probe.summary = summary;
            }
            renderDashboardDisk(path);
            if (navigationDiskPath === path) renderNavigationDiskSpace();
            if (probe.detail?.isConnected) renderDeviceSpace(probe);
        }
        activeDeviceSpaceProbes--;
        runDeviceSpaceProbes();
    }
}

async function refreshDevices() {
    if (!filesystemPath) return;
    if (deviceRefreshPending) {
        deviceRefreshQueued = true;
        return;
    }
    deviceRefreshPending = true;
    try {
        const reply = await invoke('list_devices');
        if (!Array.isArray(reply)) throw new Error('Invalid device list');
        if (deviceStatus === 'No devices found' && JSON.stringify(reply) === JSON.stringify(devices)) {
            reconcileDeviceSpaceProbes();
            return;
        }
        const activePath = activeTab()?.path;
        const previousBreadcrumbs = activePath && JSON.stringify(breadcrumbPaths(activePath));
        const previousRoots = mountedDeviceRoots(devices);
        devices = reply;
        deviceStatus = 'No devices found';
        reconcileDeviceSpaceProbes();
        renderNetworkShares();
        const presentRoots = mountedDeviceRoots(devices);
        for (const root of presentRoots) unavailableDeviceRoots.delete(root);
        for (const root of previousRoots) {
            if (!presentRoots.has(root)) unavailableDeviceRoots.add(root);
        }
        let activeDeviceRemoved = false;
        for (const tab of tabs) {
            if (isOnUnavailableDevice(tab.navigationFallback?.path)) tab.navigationFallback = null;
            if (tab.status !== 'device-unavailable' && isOnUnavailableDevice(tab.path)) {
                markDeviceUnavailable(tab);
                activeDeviceRemoved ||= tab.id === activeTabId;
            }
        }
        if (activeDeviceRemoved) renderActiveTab();
        else {
            renderDevices();
            if (activePath && previousBreadcrumbs !== JSON.stringify(breadcrumbPaths(activePath))) {
                renderBreadcrumbs(activePath);
            }
        }
    } catch {
        deviceStatus = 'Devices unavailable';
        if (!devices.length) renderDevices();
    } finally {
        deviceRefreshPending = false;
        if (deviceRefreshQueued) {
            deviceRefreshQueued = false;
            scheduleDeviceRefresh();
        }
    }
}

function devicePathKey(path) {
    const windows = /^[A-Za-z]:[\\/]|^\\\\/.test(path);
    return (windows ? path.replaceAll('\\', '/').toLowerCase() : path).replace(/\/+$/, '');
}

function deviceDisplayName(device) {
    const path = device.rootPath || device.path;
    return (path && deviceLabels.get(devicePathKey(path))) || device.name;
}

function mountedDeviceRoots(snapshot) {
    const system = devicePathKey(filesystemPath);
    const roots = snapshot.filter(device => device.mounted)
        .map(device => device.rootPath || device.path)
        .filter(validBrowsePath)
        .map(devicePathKey);
    return new Set(roots.filter(root => root && root !== system));
}

function isOnUnavailableDevice(path) {
    if (!path) return false;
    const key = devicePathKey(path);
    for (const root of unavailableDeviceRoots) {
        if (key === root || key.startsWith(`${root}/`)) return true;
    }
    return false;
}

function markDeviceUnavailable(tab) {
    closeSearch(tab);
    tab.requestId++;
    tab.status = 'device-unavailable';
    tab.waitingForPhone = false;
    tab.navigationFallback = null;
    tab.entries = [];
    tab.failures = [];
    tab.visiblePaths = [];
    tab.selected.clear();
    tab.selectionAnchor = null;
    tab.focusedPath = null;
    tab.scrollTop = 0;
    tab.renderedView = null;
}

function scheduleDeviceRefresh() {
    clearTimeout(deviceRefreshTimer);
    deviceRefreshTimer = setTimeout(() => void refreshDevices(), 120);
}

const workspaceKey = 'sfm.workspace.v1';
let workspaceItems = readWorkspace();
let draggedShortcut = null;

function readWorkspace() {
    try {
        const saved = JSON.parse(configValue(workspaceKey) || '[]');
        return Array.isArray(saved) ? saved.filter(item => validSessionPath(item?.path)
            && typeof item.name === 'string' && item.name.length > 0
            && typeof item.isDirectory === 'boolean') : [];
    } catch {
        return [];
    }
}

function saveWorkspace(items) {
    try {
        setConfigValue(workspaceKey, JSON.stringify(items), error => {
            showMessage(`Could not save Workspace: ${error?.message || String(error)}`, 'error');
        });
        workspaceItems = items;
        renderWorkspace();
        renderDashboardWorkspace();
        void updateDashboards();
        return true;
    } catch (error) {
        showMessage(`Could not save Workspace: ${error?.message || String(error)}`, 'error');
        return false;
    }
}

function addToWorkspace(tab, entries = null, clearSourceSelection = true) {
    if (!tab || tab.status !== 'ready') return;
    if (!entries) {
        entries = tab.selected.size ? selectedSafeEntries(tab) : [{
            path: tab.path, name: tab.path.split(/[\\/]+/).filter(Boolean).at(-1) || tab.path, isDirectory: true
        }];
    }
    const items = (entries || []).filter(item => !item.isLossy && validSessionPath(item.path)).map(item => ({
        path: item.path, name: item.name, isDirectory: Boolean(item.isDirectory),
        ...(item.contentType && { contentType: item.contentType })
    }));
    if (!items.length) return;
    if (saveWorkspace([...items.reverse(), ...workspaceItems]) && clearSourceSelection && activeTab() === tab) clearSelection();
}

function workspacePlace(item, container = sidebar) {
    return [...container.querySelectorAll('[data-workspace-index]')]
        .find(place => workspaceItems[Number(place.dataset.workspaceIndex)] === item);
}

function renameWorkspace(item, button) {
    if (!button?.isConnected) return;
    const input = document.createElement('input');
    input.className = 'tauri-workspace-name';
    input.setAttribute('aria-label', 'Workspace name');
    input.value = item.name;
    const editor = document.createElement('div');
    const inDashboard = button.classList.contains('tauri-workspace-card');
    if (!inDashboard && !sidebarExpanded) setSidebarExpanded(true);
    editor.className = inDashboard ? 'card tauri-workspace-card tauri-workspace-editor' : 'tauri-place';
    const container = inDashboard ? dashboardWorkspace : sidebar;
    editor.append(button.firstElementChild.cloneNode(true), input);
    button.hidden = true;
    button.after(editor);
    const finish = () => {
        editor.remove();
        button.hidden = false;
    };
    input.addEventListener('blur', finish, { once: true });
    input.addEventListener('keydown', event => {
        if (!['Enter', 'Escape'].includes(event.key)) return;
        event.preventDefault();
        event.stopPropagation();
        const name = input.value.trim();
        if (event.key === 'Enter' && name && name !== item.name) {
            const updated = { ...item, name };
            if (saveWorkspace(workspaceItems.map(entry => entry === item ? updated : entry))) {
                workspacePlace(updated, container)?.focus();
                return;
            }
        }
        finish();
        button.focus();
    });
    input.focus();
    input.select();
}

function appendWorkspaceShortcut(container, item) {
    return appendSidebarPlace(container, {
        label: item.name, path: item.path, icon: makeFileIcon(item, true),
        activate: event => {
            if (item.isDirectory) {
                if (event.ctrlKey || event.metaKey) createTab(item.path);
                else navigate(item.path);
            } else {
                void invoke('open_entry', { path: item.path }).catch(error => {
                    showMessage(`Could not open ${item.name}: ${error?.message || String(error)}`, 'error');
                });
            }
        }
    });
}

function renderWorkspace() {
    const section = sidebar.querySelector('#tauri-sidebar-workspace');
    if (!section) return;
    for (const wrap of section.querySelectorAll('.tauri-icon-wrap')) workspaceIconObserver?.unobserve(wrap);
    section.replaceChildren();
    if (!workspaceItems.length) {
        const empty = document.createElement('div');
        empty.className = 'tauri-workspace-empty';
        const label = document.createElement('span');
        label.textContent = 'Drop a file or folder';
        empty.title = label.textContent;
        const icon = document.createElement('i');
        icon.className = 'bi bi-inbox tauri-minibar-icon';
        icon.setAttribute('aria-hidden', 'true');
        empty.append(icon, label);
        section.append(empty);
    }
    workspaceItems.forEach((item, index) => {
        const row = document.createElement('div');
        const button = appendWorkspaceShortcut(row, item);
        button.classList.add('tauri-workspace-place');
        button.dataset.workspaceIndex = index;
        button.draggable = true;
        button.addEventListener('dragstart', event => {
            draggedShortcut = item;
            event.dataTransfer.effectAllowed = 'move';
            event.dataTransfer.setData('application/x-sfm-workspace', String(index));
            button.classList.add('tauri-workspace-drag-preview');
            const bounds = button.getBoundingClientRect();
            event.dataTransfer.setDragImage(button, event.clientX - bounds.left, event.clientY - bounds.top);
        });
        button.addEventListener('dragover', event => {
            if (!draggedShortcut || draggedShortcut === item) return;
            event.preventDefault();
            event.dataTransfer.dropEffect = 'move';
            button.classList.add('tauri-workspace-drop-before');
        });
        button.addEventListener('dragleave', event => {
            if (!button.contains(event.relatedTarget)) button.classList.remove('tauri-workspace-drop-before');
        });
        button.addEventListener('dragend', () => {
            button.classList.remove('tauri-workspace-drag-preview');
            section.querySelector('.tauri-workspace-drop-before')?.classList.remove('tauri-workspace-drop-before');
            draggedShortcut = null;
        });
        button.addEventListener('drop', event => {
            const dragged = draggedShortcut;
            if (!dragged || !workspaceItems.includes(dragged)) return;
            event.preventDefault();
            event.stopPropagation();
            draggedShortcut = null;
            section.querySelector('.tauri-workspace-drag-preview')?.classList.remove('tauri-workspace-drag-preview');
            button.classList.remove('tauri-workspace-drop-before');
            if (dragged === item) return;
            const next = workspaceItems.filter(entry => entry !== dragged);
            next.splice(next.indexOf(item), 0, dragged);
            if (saveWorkspace(next)) workspacePlace(dragged)?.focus();
        });
        section.append(row);
    });
}

function renderSidebar() {
    const existingWorkspace = sidebar.querySelector('.tauri-workspace-shortcuts');
    const workspace = existingWorkspace ?? document.createElement('div');
    for (const child of [...sidebar.children]) {
        if (child !== workspace) child.remove();
    }
    const placeIcons = {
        Documents: 'bi-folder', Downloads: 'bi-file-earmark', Music: 'bi-music-note',
        Pictures: 'bi-image', Videos: 'bi-camera-video'
    };
    const places = [
        { label: 'Home', path: homePath, icon: 'bi-house-door' },
        { label: DASHBOARD_LOCATION, icon: 'bi-speedometer2', path: DASHBOARD_LOCATION },
        ...userPlaces.map(place => ({ label: place.name, path: place.path, icon: placeIcons[place.name] || 'bi-folder' })),
        { label: RECENT_LOCATION, icon: 'bi-clock-history', path: recentSupported ? RECENT_LOCATION : null,
            activate: event => openRecent(event.ctrlKey || event.metaKey) }
    ];
    const placesFragment = document.createDocumentFragment();
    for (const place of places) appendSidebarPlace(placesFragment, place);
    appendSidebarPlace(placesFragment, { label: 'File System', path: filesystemPath, icon: 'bi-hdd' })
        .classList.add('tauri-filesystem-place');
    sidebar.insertBefore(placesFragment, existingWorkspace);
    const appendSection = (label, id, icon, container = sidebar) => {
        const key = `sfm.view.${id}Expanded`;
        const heading = document.createElement('button');
        heading.type = 'button';
        heading.className = 'tauri-sidebar-section';
        const chevron = document.createElement('i');
        chevron.setAttribute('aria-hidden', 'true');
        heading.title = label;
        heading.setAttribute('aria-label', label);
        const glyph = document.createElement('i');
        glyph.className = `bi ${icon} tauri-minibar-icon`;
        glyph.setAttribute('aria-hidden', 'true');
        const text = document.createElement('span');
        text.textContent = label;
        heading.append(chevron, glyph, text);

        const group = document.createElement('div');
        group.id = `tauri-sidebar-${id}`;
        group.setAttribute('role', 'group');
        group.setAttribute('aria-label', label);
        heading.setAttribute('aria-controls', group.id);
        const setExpanded = expanded => {
            group.hidden = !expanded;
            heading.setAttribute('aria-expanded', String(expanded));
            chevron.className = `bi bi-chevron-${expanded ? 'down' : 'right'}`;
        };
        setExpanded(readPreference(key, ['true', 'false'], 'true') === 'true');
        heading.addEventListener('click', () => {
            const expanded = group.hidden;
            setExpanded(expanded);
            savePreference(key, String(expanded));
        });
        container.append(heading, group);
        return group;
    };
    if (existingWorkspace) {
        const path = activeTab()?.path;
        for (const shortcut of workspace.querySelectorAll('.tauri-workspace-place')) {
            shortcut.setAttribute('aria-current', shortcut.dataset.path === path ? 'page' : 'false');
        }
    } else {
        workspace.className = 'tauri-workspace-shortcuts';
        sidebar.append(workspace);
        appendSection('Workspace', 'workspace', 'bi-pin-angle', workspace);
        renderWorkspace();
    }
    const remote = appendSection('Remote', 'remote', 'bi-cloud');
    appendSidebarPlace(remote, {
        label: NETWORK_LOCATION, icon: 'bi-hdd-network', path: NETWORK_LOCATION, activate: openNetwork
    });
    const remoteList = document.createElement('div');
    remoteList.className = 'tauri-remote-list';
    remote.append(remoteList);
    appendSection('Devices', 'devices', 'bi-device-hdd').className = 'tauri-device-list';
    renderDevices();
}

function renderTabs() {
    const hadTabFocus = document.activeElement?.matches('.tauri-tab');
    tabHeader.replaceChildren();
    const tabList = document.createElement('div');
    tabList.className = 'tauri-tabs';

    for (const tab of tabs) {
        const wrap = document.createElement('div');
        wrap.className = 'tauri-tab-wrap';
        wrap.setAttribute('role', 'presentation');
        wrap.setAttribute('aria-selected', String(tab.id === activeTabId));

        const select = document.createElement('button');
        select.className = 'tauri-tab';
        select.type = 'button';
        select.setAttribute('role', 'tab');
        select.setAttribute('aria-selected', String(tab.id === activeTabId));
        select.tabIndex = tab.id === activeTabId ? 0 : -1;
        select.textContent = providerURL(tab.path) ? breadcrumbPaths(tab.path).at(-1).label
            : tab.path === '/' ? 'File System' : tab.path.split(/[\\/]+/).filter(Boolean).at(-1) || tab.path || 'Loading';
        select.setAttribute('aria-label', tab.path === '/' ? 'File System' : tab.path || 'Loading');
        select.title = tab.path;
        select.dataset.tabId = tab.id;
        select.addEventListener('click', () => activateTab(tab.id));
        select.addEventListener('keydown', event => {
            if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
            const destinations = {
                ArrowLeft: () => cycleTabs(-1),
                ArrowRight: () => cycleTabs(1),
                Home: () => activateTab(tabs[0].id),
                End: () => activateTab(tabs.at(-1).id)
            };
            if (!Object.hasOwn(destinations, event.key)) return;
            event.preventDefault();
            destinations[event.key]();
        });

        const close = document.createElement('button');
        close.className = 'tauri-tab-close';
        close.type = 'button';
        close.title = 'Close tab';
        close.setAttribute('aria-label', `Close ${tab.path || 'folder'} tab`);
        const closeIcon = document.createElement('i');
        closeIcon.className = 'bi bi-x';
        closeIcon.setAttribute('aria-hidden', 'true');
        close.append(closeIcon);
        close.addEventListener('click', event => {
            event.stopPropagation();
            closeTab(tab.id);
        });
        wrap.append(select, close);
        tabList.append(wrap);
    }

    const add = document.createElement('button');
    add.className = 'tauri-new-tab';
    add.type = 'button';
    add.title = 'New tab';
    add.setAttribute('aria-label', 'New tab');
    const addIcon = document.createElement('i');
    addIcon.className = 'bi bi-plus-lg';
    addIcon.setAttribute('aria-hidden', 'true');
    add.append(addIcon);
    add.addEventListener('click', () => createTab(activeTab()?.path || homePath));
    tabHeader.append(tabList, add);
    if (hadTabFocus) focusActiveTab();
}

function focusActiveTab() {
    const tab = tabHeader.querySelector('[role="tab"][aria-selected="true"]');
    tab?.focus({ preventScroll: true });
    tab?.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
}

function renderState(title, detail = '', retryPath = '', loading = false) {
    const state = document.createElement('div');
    state.className = 'tauri-state';
    state.setAttribute('role', 'status');
    state.setAttribute('aria-atomic', 'true');
    const heading = document.createElement('h1');
    heading.className = 'tauri-state-title';
    heading.classList.toggle('tauri-loading', loading);
    heading.textContent = title;
    state.append(heading);
    if (detail) {
        const description = document.createElement('div');
        description.className = 'tauri-state-detail';
        description.textContent = detail;
        state.append(description);
    }
    if (retryPath) {
        const retry = document.createElement('button');
        retry.className = 'tauri-state-retry';
        retry.type = 'button';
        retry.textContent = 'Retry';
        retry.addEventListener('click', () => navigate(retryPath));
        state.append(retry);
    }
    main.replaceChildren(state);
}

function updateSelection(tab) {
    main.querySelectorAll('.tauri-entry').forEach(card => {
        const selected = tab.selected.has(card.dataset.path);
        card.classList.toggle('highlight_select', selected);
        card.setAttribute('aria-pressed', String(selected));
    });
    if (message.dataset.state === 'listing' || message.dataset.state === 'success') showListingStatus(tab, false);
    updateActionButtons();
}

function clearSelection() {
    const focused = document.activeElement;
    if (main.contains(focused) && focused.closest('.tauri-entry')) main.focus({ preventScroll: true });
    const tab = activeTab();
    if (!tab?.selected.size && !tab?.selectionAnchor) return;
    tab.selected.clear();
    tab.selectionAnchor = null;
    updateSelection(tab);
}

function selectEntry(tab, entry, event) {
    const paths = tab.visiblePaths;
    const anchorIndex = paths.indexOf(tab.selectionAnchor);
    const index = paths.indexOf(entry.path);
    if (activeTab() !== tab || tab.status !== 'ready' || index < 0) return;
    if (event.shiftKey && anchorIndex >= 0) {
        if (!event.ctrlKey && !event.metaKey) tab.selected.clear();
        paths.slice(Math.min(anchorIndex, index), Math.max(anchorIndex, index) + 1)
            .forEach(path => tab.selected.add(path));
    } else if (event.ctrlKey || event.metaKey) {
        if (tab.selected.has(entry.path)) tab.selected.delete(entry.path);
        else tab.selected.add(entry.path);
        tab.selectionAnchor = entry.path;
    } else {
        tab.selected.clear();
        tab.selected.add(entry.path);
        tab.selectionAnchor = entry.path;
    }
    updateSelection(tab);
}

function closeFileMenu(restoreFocus = true) {
    if (!fileMenuContext) return;
    const { card } = fileMenuContext;
    fileMenuContext = null;
    fileMenu.classList.add('hidden');
    fileMenu.replaceChildren();
    if (restoreFocus && card.isConnected) card.focus({ preventScroll: true });
}

function renderFileMenu() {
    const context = fileMenuContext;
    const { tab, entry, card, x, y, placePath } = context;
    const sidebarActions = sidebarPlaceActions.get(card);
    const shortcut = card.dataset.workspaceIndex === undefined ? null : workspaceItems[Number(card.dataset.workspaceIndex)];
    const title = shortcut ? 'Workspace actions' : placePath || sidebarActions ? 'Location actions' : entry ? 'File actions' : 'Folder actions';
    const localEntry = validSessionPath(entry?.path);
    const canOpen = entry && (entry.isDirectory || localEntry) && !entry.isLossy
        && tab.selected.size === 1 && canActivateEntry(tab);
    const folderApp = canOpen && localEntry && entry.isDirectory && folderApps()[entry.path];
    const flyouts = {
        'New Document': async () => {
            const { folder, names } = await invoke('list_document_templates');
            return [
                ['Open Templates Folder', () => navigate(folder)],
                ...names.map(name => {
                    const dot = name.lastIndexOf('.');
                    return [dot > 0 ? name.slice(0, dot) : name,
                        () => void createEntry('create_document', 'Document', { name })];
                })
            ];
        },
        'Open With': async () => {
            const apps = await invoke('open_with', { path: entry.path });
            if (!Array.isArray(apps)) return [['Open With is unavailable on this platform']];
            return [
                ...(folderApp ? [
                    [`Open in ${folderApp.name}`, () => void launchAssociatedApp(context, folderApp.id)],
                    null
                ] : []),
                ...apps.filter(app => app.id !== folderApp?.id)
                    .map(app => [app.name, () => void launchAssociatedApp(context, app.id)]),
                ['Open With Other…', () => void launchAssociatedApp(context)],
                ...(folderApp ? [['Forget App for This Folder', () => void forgetFolderApp(entry.path)]] : [])
            ];
        },
        Sort: () => Array.from(sortSelect.options, option => [
            option.textContent, () => setSortMode(...option.value.split(':')), option.selected
        ]),
        Compress: () => archiveFormats.filter(format => format === zipFormat || (copySupported && (!windowsNetwork() || zipCompressionSupported))).map(format => [
            format.suffix.slice(1), () => archiveSelected('compress', format)
        ]),
        'Group By': () => Array.from(groupSelect.options, option => [
            option.textContent, () => setGroupMode(option.value), option.selected
        ]),
        View: () => ['grid', 'list'].map(mode => [
            mode === 'grid' ? 'Grid' : 'List', () => setViewMode(mode), viewMode === mode
        ])
    };
    const flyoutLink = label => [label, () => {
        openFileMenuFlyout(fileMenu.querySelector(`[data-menu-flyout="${label}"]`), flyouts[label], true);
    }, true];
    const diskUsageItems = (path, enabled, divider = false) => navigator.platform.startsWith('Linux')
        ? [...(divider ? [null] : []), ['Disk Usage Analyzer', enabled && (() => void openFolderTool(tab, path, 'disk_usage_analyzer'))]]
        : [];
    const items = shortcut ? [
            ['Rename', () => renameWorkspace(shortcut, card)],
            null,
            ['Remove From Workspace', () => saveWorkspace(workspaceItems.filter(item => item.path !== shortcut.path))],
            ['Open Location', () => void invoke('parent_directory', { path: shortcut.path }).then(parent => {
                if (parent && activeTab() === tab && ownsRequest(tab, context.path, context.requestId)) navigate(parent);
            }).catch(error => showMessage(error?.message || String(error), 'error'))]
        ] : placePath ? [
            ['Open', () => navigate(placePath)],
            ['Open in New Tab', () => createTab(placePath)],
            ['Open in New Window', () => void openNewWindow(placePath)],
            ...diskUsageItems(placePath, validSessionPath(placePath) && canActivateEntry(tab))
        ] : sidebarActions ? [] : !entry ? [
            ['New Folder', !newFolderButton.disabled && createFolder],
            ['New Tab', () => createTab(tab.path)],
            newFolderButton.disabled ? ['New Document'] : flyoutLink('New Document'),
            null,
            flyoutLink('Sort'),
            flyoutLink('Group By'),
            flyoutLink('View'),
            ['Add to Workspace', canActivateEntry(tab) && (() => addToWorkspace(tab))],
            null,
            ['Paste', !pasteButton.disabled && pasteCopied],
            ['Select All', Boolean(tab.visiblePaths.length) && selectAll],
            ['Open in Terminal', validSessionPath(tab.path) && canActivateEntry(tab) && (() => void openFolderTool(tab, tab.path))],
            ...diskUsageItems(tab.path, validSessionPath(tab.path) && canActivateEntry(tab)),
            ['Properties', !propertiesButton.disabled && !tab.selected.size && (() => showProperties())]
        ] : [
            ['Open', canOpen && (() => void activateEntry(tab, entry))],
            ...(entry.isDirectory ? [
                ['Open in New Tab', canOpen && (() => createTab(entry.path))],
                ['Open in New Window', canOpen && (() => void openNewWindow(entry.path))]
            ] : []),
            canOpen && localEntry ? flyoutLink('Open With') : ['Open With'],
            null,
            ...(entry.isDirectory
                ? [flyoutLink('Sort'), null, ['Add to Workspace', canActivateEntry(tab) && (() => addToWorkspace(tab))]]
                : [['Add to Workspace', canActivateEntry(tab) && (() => addToWorkspace(tab))], null, flyoutLink('Sort')]),
            null,
            ['Cut', !cutButton.disabled && (() => copySelected('move'))],
            ['Copy', !copyButton.disabled && (() => copySelected())],
            ['Rename', !renameButton.disabled && renameSelected],
            null,
            archiveActions.compress.button.disabled ? ['Compress'] : flyoutLink('Compress'),
            ...(isArchiveEntry(entry) ? [['Extract', !archiveActions.extract.button.disabled && (() => archiveSelected('extract'))]] : []),
            null,
            ...(!trashMenu.hidden ? [[trashButton.title, !trashButton.disabled && moveToTrash]] : []),
            ['Delete Permanently', !deleteMenu.classList.contains('disabled') && requestDelete],
            ...(entry.isDirectory ? [
                null, ['Open in Terminal', localEntry && !entry.isLossy && canActivateEntry(tab) && (() => void openFolderTool(tab, entry.path))],
                ...diskUsageItems(entry.path, localEntry && !entry.isLossy && canActivateEntry(tab), true)
            ] : []),
            null,
            ['Properties', !propertiesButton.disabled && (() => showProperties())]
        ];
    if (sidebarActions) {
        if (items.length) items.push(null);
        items.push(...sidebarActions);
    }
    fileMenu.replaceChildren();
    for (const item of items) {
        if (!item) {
            const divider = document.createElement('hr');
            divider.setAttribute('role', 'separator');
            fileMenu.append(divider);
            continue;
        }
        const [label, action, keepsMenu, checked] = item;
        const button = document.createElement('button');
        button.type = 'button';
        button.tabIndex = -1;
        button.textContent = label;
        button.setAttribute('role', checked === undefined ? 'menuitem' : 'menuitemradio');
        if (checked !== undefined) button.setAttribute('aria-checked', String(checked));
        if (Object.hasOwn(flyouts, label) && action) {
            button.dataset.menuFlyout = label;
            button.setAttribute('aria-haspopup', 'menu');
            button.setAttribute('aria-expanded', 'false');
            button.addEventListener('pointerenter', event => {
                if (event.pointerType === 'mouse') openFileMenuFlyout(button, flyouts[label], false);
            });
        } else {
            button.addEventListener('pointerenter', () => closeFileMenuFlyout());
        }
        button.disabled = !action;
        if (action) button.addEventListener('click', () => {
            if (fileMenuContext !== context || !card.isConnected || activeTab() !== tab
                || !ownsRequest(tab, context.path, context.requestId)) {
                closeFileMenu();
                return;
            }
            if (!keepsMenu) closeFileMenu();
            action();
        });
        fileMenu.append(button);
    }
    fileMenu.classList.remove('hidden');
    fileMenu.setAttribute('aria-label', title);
    fileMenu.style.left = `${Math.max(6, Math.min(x, innerWidth - fileMenu.offsetWidth - 6))}px`;
    fileMenu.style.top = `${Math.max(6, Math.min(y, innerHeight - fileMenu.offsetHeight - 6))}px`;
    (fileMenu.querySelector('button[aria-checked="true"]') || fileMenu.querySelector('button:enabled'))
        ?.focus({ preventScroll: true });
}

function closeFileMenuFlyout(restoreFocus = false) {
    const trigger = fileMenu.querySelector('[data-menu-flyout][aria-expanded="true"]');
    const dropdown = fileMenu.querySelector('.tauri-menu-flyout');
    if (!dropdown) return;
    dropdown.remove();
    trigger.setAttribute('aria-expanded', 'false');
    if (restoreFocus) trigger.focus({ preventScroll: true });
}

function openFileMenuFlyout(trigger, options, focus) {
    if (trigger.getAttribute('aria-expanded') === 'false') closeFileMenuFlyout();
    let dropdown = fileMenu.querySelector('.tauri-menu-flyout');
    if (!dropdown) {
        dropdown = document.createElement('div');
        dropdown.className = 'tauri-file-menu tauri-menu-flyout';
        dropdown.setAttribute('role', 'menu');
        dropdown.setAttribute('aria-label', trigger.dataset.menuFlyout === 'Sort' ? 'Sort files' : trigger.dataset.menuFlyout);
        const context = fileMenuContext;
        const populate = items => {
            const focusOption = document.activeElement === trigger || dropdown.contains(document.activeElement);
            dropdown.replaceChildren();
            for (const item of items) {
                if (!item) {
                    dropdown.append(document.createElement('hr'));
                    continue;
                }
                const [label, action, checked] = item;
                const option = document.createElement('button');
                option.type = 'button';
                option.tabIndex = -1;
                option.setAttribute('role', checked === undefined ? 'menuitem' : 'menuitemradio');
                if (checked !== undefined) option.setAttribute('aria-checked', String(checked));
                option.textContent = label;
                option.disabled = !action;
                if (action) option.addEventListener('click', () => {
                    const { tab, card, path, requestId } = context;
                    const valid = fileMenuContext === context && card.isConnected
                        && activeTab() === tab && ownsRequest(tab, path, requestId);
                    closeFileMenu();
                    if (valid) action();
                });
                dropdown.append(option);
            }
            const menuBounds = fileMenu.getBoundingClientRect();
            const rowBounds = trigger.getBoundingClientRect();
            const width = dropdown.offsetWidth;
            dropdown.style.left = `${menuBounds.right + width + 6 <= innerWidth
                ? menuBounds.right - 1 : Math.max(6, menuBounds.left - width + 1)}px`;
            dropdown.style.top = `${Math.max(6, Math.min(rowBounds.top, innerHeight - dropdown.offsetHeight - 6))}px`;
            if (focusOption) dropdown.querySelector('[aria-checked="true"], button:enabled')?.focus({ preventScroll: true });
        };
        fileMenu.append(dropdown);
        trigger.setAttribute('aria-expanded', 'true');
        const items = options();
        if (items instanceof Promise) {
            if (focus) trigger.focus({ preventScroll: true });
            const subject = trigger.dataset.menuFlyout === 'New Document' ? 'templates' : 'applications';
            populate([[`Loading ${subject}…`]]);
            dropdown.firstElementChild?.classList.add('tauri-loading');
            items.then(
                choices => { if (dropdown.isConnected) populate(choices); },
                () => { if (dropdown.isConnected) populate([[`Could not load ${subject}`]]); }
            );
        } else {
            populate(items);
        }
    }
    if (focus) (dropdown.querySelector('[aria-checked="true"]') || dropdown.querySelector('button:enabled'))?.focus({ preventScroll: true });
}

async function openFolderTool(tab, path, command = 'open_terminal') {
    if (!tab || !canActivateEntry(tab)) return;
    const { path: ownerPath, requestId } = tab;
    try {
        await invoke(command, { path });
    } catch (error) {
        if (activeTab() === tab && ownsRequest(tab, ownerPath, requestId)) {
            const name = command === 'open_terminal' ? 'terminal' : 'Disk Usage Analyzer';
            showMessage(`Could not open ${name}: ${error?.message || String(error)}`, 'error');
        }
    }
}

function folderApps() {
    return JSON.parse(configValue('sfm.folderApps') ?? '{}');
}

function cacheFolderApp(path, app) {
    const apps = folderApps();
    if (app) apps[path] = app;
    else delete apps[path];
    const value = JSON.stringify(apps);
    if (nativeConfig) configValues.set('sfm.folderApps', value);
    else localStorage.setItem('sfm.folderApps', value);
}

async function forgetFolderApp(path) {
    try {
        await invoke('open_with_other', { path, forget: true });
        cacheFolderApp(path, null);
    } catch (error) {
        showMessage(`Could not forget folder preference: ${error?.message || error}`, 'error');
    }
}

async function launchAssociatedApp({ tab, entry, path, requestId }, appId) {
    try {
        if (appId === undefined) {
            const app = await invoke('open_with_other', { path: entry.path });
            if (app && entry.isDirectory) cacheFolderApp(entry.path, app);
        } else {
            await invoke('open_with', { path: entry.path, appId });
        }
    } catch (error) {
        if (activeTab() === tab && ownsRequest(tab, path, requestId)) {
            showMessage(`Could not open ${entry.name}: ${error?.message || String(error)}`, 'error');
        }
    }
}

function openFileMenu(card, x, y, placePath = null) {
    const tab = activeTab();
    const entry = tab?.entries.find(item => item.path === card.dataset.path);
    if (!tab || (tab.status !== 'ready' && !sidebarPlaceActions.has(card)) || document.querySelector('dialog[open]')) return;
    closeFileMenu(false);
    card.focus({ preventScroll: true });
    if (!placePath && entry && card !== main && !tab.selected.has(entry.path)) selectEntry(tab, entry, {});
    fileMenuContext = { tab, entry, card, x, y, placePath, path: tab.path, requestId: tab.requestId };
    renderFileMenu();
}

function canActivateEntry(tab) {
    if (activeTab() !== tab || tab.status !== 'ready' || tab.busy
        || deleteDialog.open || conflictDialog.open || viewDialog.open) return false;
    return true;
}

async function activateEntry(tab, entry) {
    if (!canActivateEntry(tab)) return;
    if (entry.isLossy) {
        showMessage(`Cannot open a ${entry.isDirectory ? 'folder' : 'file'} with an unsupported path encoding.`, 'error');
        return;
    }
    if (entry.isDirectory) { navigate(entry.path); return; }
    if (!validSessionPath(entry.path)) {
        showMessage('Opening files requires a mounted filesystem path.', 'error');
        return;
    }
    const path = tab.path;
    const requestId = tab.requestId;
    try {
        await invoke('open_entry', { path: entry.path });
        if (activeTab() === tab && ownsRequest(tab, path, requestId)) showMessage(`Opened ${entry.name}.`, 'success');
    } catch (error) {
        if (activeTab() === tab && ownsRequest(tab, path, requestId)) showMessage(`Could not open ${entry.name}: ${error?.message || String(error)}`, 'error');
    }
}

function navigateSelection(event) {
    const tab = activeTab();
    if (!tab || tab.status !== 'ready') return;
    if (virtualView) {
        navigateVirtualView(tab, event);
        return;
    }
    const cards = Array.from(main.querySelectorAll('.tauri-entry')).filter(card => card.getClientRects().length);
    if (!cards.length) return;
    event.preventDefault();
    const focused = cards.indexOf(document.activeElement);
    const remembered = cards.findIndex(card => card.dataset.path === tab.focusedPath);
    const index = focused >= 0 ? focused : remembered;
    let next = index < 0 ? 0 : index;
    if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = cards.length - 1;
    else if (index >= 0 && ['ArrowLeft', 'ArrowRight'].includes(event.key)) {
        next = Math.max(0, Math.min(cards.length - 1, index + (event.key === 'ArrowLeft' ? -1 : 1)));
    } else if (index >= 0 && ['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown'].includes(event.key)) {
        const direction = ['ArrowUp', 'PageUp'].includes(event.key) ? -1 : 1;
        const current = cards[index].getBoundingClientRect();
        const page = event.key.startsWith('Page');
        const targetY = current.top + (page ? direction * main.clientHeight : 0);
        const candidates = cards.map((card, i) => ({ i, rect: card.getBoundingClientRect() }))
            .filter(item => direction * (item.rect.top - current.top) > 1);
        candidates.sort((a, b) => Math.abs(a.rect.top - targetY) - Math.abs(b.rect.top - targetY)
            || Math.abs((a.rect.left + a.rect.width / 2) - (current.left + current.width / 2))
                - Math.abs((b.rect.left + b.rect.width / 2) - (current.left + current.width / 2)));
        if (candidates.length) next = candidates[0].i;
    }
    const card = cards[next];
    const entry = tab.entries.find(item => item.path === card.dataset.path);
    if (!entry) return;
    if (event.shiftKey && !tab.selectionAnchor) tab.selectionAnchor = cards[index >= 0 ? index : next].dataset.path;
    if (event.key === ' ' || event.shiftKey || !(event.ctrlKey || event.metaKey)) selectEntry(tab, entry, event);
    card.focus({ preventScroll: true });
    card.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
}

function virtualViewport(view, section) {
    const viewport = main.getBoundingClientRect();
    const top = section.rows.getBoundingClientRect().top;
    const headerBottom = view.header?.getBoundingClientRect().bottom ?? viewport.top;
    return { top: Math.max(viewport.top, headerBottom) - top, bottom: viewport.top + main.clientHeight - top };
}

function positionVirtualCard(view, section, card, index) {
    const offset = index - section.start;
    card.style.top = `${Math.floor(offset / view.columns) * view.stride}px`;
    if (view.grid) {
        const column = offset % view.columns;
        card.style.insetInlineStart = `calc(${100 * column / view.columns}% + ${view.gap * column / view.columns}px)`;
    }
}

function layoutVirtualRows(scrollTop) {
    const view = virtualView;
    if (!view) return scrollTop;
    const style = getComputedStyle(view.sections[0].rows.parentElement);
    const columns = view.grid ? style.gridTemplateColumns.split(/\s+/).length : 1;
    const gap = view.grid ? parseFloat(style.columnGap) || 0 : 0;
    if (view.columns === columns && view.gap === gap) return scrollTop;
    const scrollDelta = scrollTop - main.scrollTop;
    const anchor = view.columns && (view.sections.find(section =>
        virtualViewport(view, section).top + scrollDelta < section.rows.offsetHeight) ?? view.sections.at(-1));
    const oldOffset = anchor ? virtualViewport(view, anchor).top + scrollDelta : 0;
    const oldRow = anchor ? Math.max(0, Math.floor(oldOffset / view.stride)) : 0;
    const oldRowTop = oldRow * (view.stride ?? 0);
    const anchorIndex = oldRow * (view.columns ?? 0);
    const oldTop = anchor ? anchor.rows.getBoundingClientRect().top + main.scrollTop : 0;
    view.columns = columns;
    view.gap = gap;
    view.stride = view.rowHeight + gap;
    view.rowCount = 0;
    for (const section of view.sections) {
        section.firstRow = view.rowCount;
        section.rowCount = Math.ceil((section.end - section.start) / columns);
        view.rowCount += section.rowCount;
        section.rows.style.height = `${section.rowCount * view.stride - gap}px`;
        if (view.grid) {
            section.rows.style.setProperty('--virtual-card-width', `calc((${100 / columns}% - ${gap * (columns - 1) / columns}px) * var(--grid-card-scale))`);
        }
    }
    for (const [index, card] of view.cards) {
        const section = view.sections.find(section => index < section.end);
        positionVirtualCard(view, section, card, index);
    }
    if (!anchor) return scrollTop;
    const newTop = anchor.rows.getBoundingClientRect().top + main.scrollTop;
    return scrollTop + newTop - oldTop + Math.floor(anchorIndex / columns) * view.stride - oldRowTop;
}

function renderVirtualRows(reusableCards = new Map()) {
    const view = virtualView;
    if (!view) return;
    const { tab, sections, entries, columns, stride, cards } = view;
    const wanted = new Set();
    const visible = new Set();
    const ranges = sections.map(section => {
        const viewport = virtualViewport(view, section);
        const first = section.start + Math.max(0, Math.floor(viewport.top / stride)) * columns;
        const end = Math.min(section.end, section.start + Math.ceil(viewport.bottom / stride) * columns);
        for (let index = first; index < end; index++) visible.add(index);
        const start = Math.max(section.start, first - VIRTUAL_OVERSCAN * columns);
        const limit = Math.min(section.end, end + VIRTUAL_OVERSCAN * columns);
        const indices = [];
        for (let index = start; index < limit; index++) {
            wanted.add(index);
            indices.push(index);
        }
        return { section, indices };
    });
    for (const [index, card] of cards) {
        if (card === document.activeElement && !wanted.has(index)) {
            ranges.find(({ section }) => index < section.end).indices.push(index);
            wanted.add(index);
        }
        if (wanted.has(index)) continue;
        const icon = card.querySelector('.tauri-icon-wrap');
        unobservePreview(icon);
        nativeIconObserver?.unobserve(icon);
        unobserveFolderSizeCard(card);
        card.remove();
        cards.delete(index);
    }
    for (const { section, indices } of ranges) {
        let next = null;
        for (const index of indices.sort((a, b) => b - a)) {
            let card = cards.get(index);
            if (!card) {
                card = reusableCards.get(entries[index].path) || makeEntry(entries[index], tab);
                positionVirtualCard(view, section, card, index);
                section.rows.insertBefore(card, next);
                cards.set(index, card);
            }
            next = card;
        }
    }
    view.firstVisible = visible.values().next().value ?? wanted.values().next().value ?? 0;
    const remembered = [...visible].find(index => entries[index].path === tab.focusedPath);
    const focused = document.activeElement;
    const tabStop = main.contains(focused) && focused.matches('.tauri-entry')
        ? focused : cards.get(remembered ?? view.firstVisible);
    for (const card of cards.values()) card.tabIndex = card === tabStop ? 0 : -1;
}

function navigateVirtualView(tab, event) {
    const view = virtualView;
    const { entries, sections, columns, rowHeight, stride } = view;
    const index = tab.visiblePaths.indexOf(tab.focusedPath);
    const page = Math.max(1, Math.floor((main.clientHeight - (view.header?.offsetHeight ?? 0)) / stride));
    const rowSteps = { ArrowUp: -1, ArrowDown: 1, PageUp: -page, PageDown: page };
    let next = index;
    if (index < 0) next = view.firstVisible;
    else if (event.key === 'ArrowLeft') next--;
    else if (event.key === 'ArrowRight') next++;
    else if (rowSteps[event.key]) {
        const section = sections.find(section => index < section.end);
        const offset = index - section.start;
        const currentRow = section.firstRow + Math.floor(offset / columns);
        const row = Math.max(0, Math.min(view.rowCount - 1, currentRow + rowSteps[event.key]));
        const target = sections.find(section => row < section.firstRow + section.rowCount);
        next = Math.min(target.end - 1, target.start + (row - target.firstRow) * columns + offset % columns);
    }
    if (event.key === 'Home') next = 0;
    if (event.key === 'End') next = entries.length - 1;
    next = Math.max(0, Math.min(entries.length - 1, next));
    event.preventDefault();
    const section = sections.find(section => next < section.end);
    const viewport = virtualViewport(view, section);
    const top = Math.floor((next - section.start) / columns) * stride;
    if (top < viewport.top) main.scrollTop += top - viewport.top;
    else if (top + rowHeight > viewport.bottom) main.scrollTop += top + rowHeight - viewport.bottom;
    renderVirtualRows();
    if (event.shiftKey && !tab.selectionAnchor) tab.selectionAnchor = entries[index < 0 ? next : index].path;
    if (event.key === ' ' || event.shiftKey || !(event.ctrlKey || event.metaKey)) selectEntry(tab, entries[next], event);
    view.cards.get(next)?.focus({ preventScroll: true });
    renderVirtualRows();
}

const providerVideoTypes = new Map([
    ['mp4', 'video/mp4'], ['mov', 'video/quicktime'], ['webm', 'video/webm'],
    ['mkv', 'video/x-matroska'], ['avi', 'video/x-msvideo']
]);

function makeFileIcon(entry, workspaceShortcut = false) {
    const wrap = document.createElement('span');
    wrap.className = 'tauri-icon-wrap';
    wrap.setAttribute('aria-hidden', 'true');
    let type = typeof entry.contentType === 'string' ? entry.contentType.toLowerCase() : '';
    // Provider listings may omit MIME data. Infer only the icon, without opening the URL.
    if (!entry.isDirectory && (!type || type === 'application/octet-stream') && providerURL(entry.path)) {
        const extension = entry.name?.match(/\.([a-z0-9]+)$/i)?.[1].toLowerCase();
        type = providerVideoTypes.get(extension) || type;
    }
    let icon;
    // Loading the bundled folder SVG can stall WebKitGTK before the native icon arrives.
    if (entry.isDirectory && nativeConfig && !windowsNetwork()) {
        icon = document.createElement('i');
        icon.className = 'bi bi-folder-fill';
    } else if (entry.isDirectory || type.startsWith('image/') || !type || type === 'application/octet-stream') {
        icon = document.createElement('img');
        icon.src = entry.isDirectory ? 'icons/folder.svg' : type.startsWith('image/') ? 'icons/image-generic.svg' : 'icons/file.png';
        icon.alt = '';
    } else {
        icon = document.createElement('i');
        let glyph = 'bi-file-earmark';
        if (type.startsWith('audio/')) glyph = 'bi-file-earmark-music';
        else if (type.startsWith('video/')) glyph = 'bi-file-earmark-play';
        else if (type === 'application/pdf') glyph = 'bi-file-earmark-pdf';
        else if (/zip|tar|gzip|compressed|archive|rar/.test(type)) glyph = 'bi-file-earmark-zip';
        else if (/spreadsheet|ms-excel/.test(type)) glyph = 'bi-file-earmark-spreadsheet';
        else if (/msword|wordprocessing/.test(type)) glyph = 'bi-file-earmark-word';
        else if (/javascript|typescript|json|xml|html|css|x-sh/.test(type)) glyph = 'bi-file-earmark-code';
        else if (type.startsWith('text/')) glyph = 'bi-file-earmark-text';
        else if (type === 'application/x-msdownload') glyph = 'bi-file-earmark-binary';
        icon.className = `bi ${glyph}`;
    }
    icon.classList.add('tauri-entry-icon');
    wrap.append(icon);
    for (const [visible, glyph, label] of [
        [entry.isSymlink === true, 'bi-arrow-return-right', 'Symbolic link'],
        [entry.isWritable === false, 'bi-lock-fill', 'Read only']
    ]) {
        if (!visible) continue;
        const emblem = document.createElement('i');
        emblem.className = `bi ${glyph} tauri-icon-emblem ${glyph === 'bi-lock-fill' ? 'tauri-icon-readonly' : 'tauri-icon-symlink'}`;
        emblem.title = label;
        wrap.append(emblem);
    }
    if (!workspaceShortcut && !entry.isDirectory && !entry.isLossy && validSessionPath(entry.path)
        && (type.startsWith('image/') || type.startsWith('video/'))) {
        previewTargets.set(wrap, entry);
        if (previewObserver) previewObserver.observe(wrap);
        else queueMicrotask(() => loadImagePreview(wrap, entry));
    }
    const windowsPath = /^[A-Za-z]:[\\/]|^\\\\/.test(entry.path);
    if (workspaceShortcut || windowsPath || entry.isDirectory || (type && !type.startsWith('image/'))) {
        const request = {
            contentType: entry.isDirectory ? 'inode/directory' : type || 'application/octet-stream',
            isDirectory: !!entry.isDirectory
        };
        if (entry.isDirectory && entry.folderIcon && !workspaceShortcut) request.folderIcon = entry.folderIcon;
        if (!entry.isDirectory && (windowsPath || (workspaceShortcut && (!type || type === 'application/octet-stream')))) {
            const extension = entry.path.split(/[\\/]/).at(-1).match(/\.([\p{L}\p{N}_+-]+)$/u)?.[1]?.toLowerCase() ?? '';
            request.extension = new TextEncoder().encode(extension).length <= 64 ? extension : '';
        }
        const target = { args: request, fallback: icon };
        nativeIconTargets.set(wrap, target);
        const observer = workspaceShortcut ? workspaceIconObserver : nativeIconObserver;
        if (observer) observer.observe(wrap);
        else queueMicrotask(() => loadNativeIcon(wrap, target));
    }
    return wrap;
}

function makeEntry(entry, tab) {
    const card = makeEntryCard(entry, 'tauri-entry', entry.displayName || entry.name);
    card.tabIndex = entry.path === (tab.focusedPath || tab.visiblePaths[0]) ? 0 : -1;
    card.dataset.path = entry.path;
    markCutEntry(card);
    card.setAttribute('aria-pressed', String(tab.selected.has(entry.path)));
    card.classList.toggle('highlight_select', tab.selected.has(entry.path));
    card.addEventListener('click', event => {
        card.focus({ preventScroll: true });
        selectEntry(tab, entry, event);
        if (event.detail === 1 && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey
            && event.target.closest('.tauri-icon-wrap, .tauri-entry-name')) void activateEntry(tab, entry);
    });
    card.addEventListener('focus', () => {
        if (activeTab() !== tab) return;
        main.querySelector('.tauri-entry[tabindex="0"]')?.setAttribute('tabindex', '-1');
        card.tabIndex = 0;
        tab.focusedPath = entry.path;
    });
    card.addEventListener('dblclick', event => {
        if (!event.target.closest('.tauri-icon-wrap, .tauri-entry-name')) void activateEntry(tab, entry);
    });
    card.addEventListener('keydown', event => {
        if (event.key === 'Enter') {
            event.preventDefault();
            event.stopPropagation();
            if (entry.isDirectory && (event.ctrlKey || event.metaKey)) {
                if (!entry.isLossy && canActivateEntry(tab)) createTab(entry.path);
                return;
            }
            void activateEntry(tab, entry);
        }
    });

    return card;
}

function makeEntryCard(entry, className, displayName = entry.name) {
    const card = document.createElement('button');
    card.className = `card ${className}`;
    card.type = 'button';
    card.title = entry.path;
    card.setAttribute('aria-label', [displayName, entry.isSymlink === true ? 'symbolic link' : '', entry.isWritable === false ? 'read only' : ''].filter(Boolean).join(', '));
    const name = document.createElement('span');
    name.className = 'tauri-entry-name';
    name.textContent = displayName;
    card.append(makeFileIcon(entry));
    const content = viewMode === 'list' ? card : document.createElement('span');
    if (viewMode !== 'list') { content.className = 'tauri-entry-content'; card.append(content); }
    const visible = viewMode === 'list' ? listColumns : gridColumns;
    if (sortBy === 'size' && !visible.includes('size') && entry.isDirectory
        && !folderSizeUnavailable(entry) && !folderSizeResults.has(entry)) {
        folderSizeTargets.set(card, entry);
        folderSizeObserver.observe(card);
    }
    for (const key of visible) {
        if (key === 'name') { content.append(name); continue; }
        const folderSize = key === 'size' && entry.isDirectory;
        const text = columnText(entry, key);
        if (viewMode === 'grid' && !folderSize && (text === '-' || text === '---')) continue;
        const detail = document.createElement('span');
        detail.className = 'tauri-entry-detail';
        detail.dataset.column = key;
        detail.textContent = text;
        if (folderSize) {
            const reason = folderSizeUnavailable(entry);
            const result = folderSizeResults.get(entry);
            if (reason) detail.title = reason;
            else if (result) {
                detail.textContent = result.error ? '—' : formatSize(result.bytes);
                detail.title = result.error || '';
            } else {
                folderSizeTargets.set(detail, entry);
                folderSizeObserver.observe(detail);
            }
        }
        content.append(detail);
    }
    return card;
}

function formatModified(timestamp) {
    const date = new Date(timestamp * 1000);
    return Number.isFinite(timestamp) && Number.isFinite(date.getTime())
        ? new Intl.DateTimeFormat('en', { dateStyle: 'medium', timeStyle: 'short' }).format(date)
        : '---';
}

function formatSize(bytes) {
    if (!Number.isFinite(bytes) || bytes < 0) return '-';
    if (bytes === 0) return '0 bytes';
    const units = [' Bytes', ' kB', ' MB', ' GB', ' TB', ' PB', ' EB'];
    let size = bytes;
    let index = 0;
    while (size >= 1024 && index < units.length - 1) {
        size /= 1024;
        index++;
    }
    return `${index ? size.toFixed(1) : size}${units[index]}`;
}

function folderSizeStatus(entry) {
    const reason = folderSizeUnavailable(entry);
    if (reason) return reason;
    const result = document.createElement('span');
    result.setAttribute('role', 'status');
    result.textContent = 'Calculating…';
    const action = document.createElement('button');
    action.type = 'button';
    action.className = 'tauri-folder-size-action';
    action.textContent = 'Cancel size calculation';
    action.addEventListener('click', () => {
        if (result.dataset.cancelled) {
            delete result.dataset.cancelled;
            result.textContent = 'Calculating…';
            action.textContent = 'Cancel size calculation';
            folderSizeQueue.add(result);
            void scanFolderSizes();
        } else {
            cancelFolderSize(result);
            result.dataset.cancelled = 'true';
            result.textContent = 'Calculation cancelled';
            action.textContent = 'Recalculate size';
        }
    });
    folderSizeTargets.set(result, entry);
    folderSizeQueue.add(result);
    const controls = document.createElement('span');
    controls.append(result, action);
    return controls;
}

function unixPermissionFields(permissions) {
    if (!permissions || !Number.isInteger(permissions.mode)) return [];
    const { mode, uid, gid } = permissions;
    const accessAt = shift => ['Read', 'Write', 'Execute']
        .filter((_, index) => mode & (1 << (shift + 2 - index))).join(', ') || 'No access';
    return [
        [`Owner (UID ${uid})`, accessAt(6)],
        [`Group (GID ${gid})`, accessAt(3)],
        ['Others', accessAt(0)],
        ['Mode', mode.toString(8).padStart(4, '0')]
    ];
}

function propertyFields(details, fields) {
    details.replaceChildren();
    for (const [label, value] of fields) {
        const term = document.createElement('dt');
        const description = document.createElement('dd');
        term.textContent = label;
        description.append(value ?? 'Unknown');
        details.append(term, description);
    }
}

async function renderProperties(content, selected, path) {
    const status = document.createElement('p');
    status.classList.add('tauri-loading');
    status.setAttribute('role', 'status');
    status.textContent = 'Loading properties…';
    content.append(status);
    try {
        const windows = windowsNetwork();
        const entry = selected && (!windows || selected.isLossy) ? selected
            : await invoke('entry_properties', { path: selected?.path ?? path });
        const basic = document.createElement('section');
        basic.className = 'tauri-properties-basic';
        const details = document.createElement('dl');
        const contents = document.createElement('span');
        contents.textContent = entry.isDirectory ? 'Counting…' : '1 file';
        const access = value => value === true ? 'Yes' : value === false ? 'No' : 'Unknown';
        propertyFields(details, [
            ['Name', entry.displayName || entry.name],
            ['Path', entry.path],
            ['Type', entry.isDirectory ? 'Folder' : entry.contentType],
            ['Contents', contents],
            ['Size', entry.isDirectory ? folderSizeStatus(entry) : formatSize(entry.size)],
            ['Modified', formatModified(entry.mtime)],
            ['Accessed', formatModified(entry.atime)],
            ['Created', formatModified(entry.created)],
            ['Changed', formatModified(entry.ctime)],
            ['Symbolic link', access(entry.isSymlink)]
        ]);
        basic.append(makeFileIcon(entry), details);
        if ((navigator.platform.startsWith('Linux') || (windows && !entry.isDirectory))
            && !entry.isLossy && validSessionPath(entry.path)) {
            const openWith = document.createElement('button');
            openWith.type = 'button';
            openWith.textContent = 'Open With…';
            openWith.addEventListener('click', async () => {
                const tab = activeTab();
                openWith.disabled = true;
                try {
                    await launchAssociatedApp({ tab, entry, path: tab.path, requestId: tab.requestId });
                } finally {
                    openWith.disabled = false;
                }
            });
            basic.append(openWith);
        }
        const windowsFields = rights => [
            ['Read for current user', access(rights.read)],
            ['Write for current user', access(rights.write)],
            ['Delete for current user', access(rights.delete)]
        ];
        const permissionFields = entry.windowsAccess ? windowsFields(entry.windowsAccess) : unixPermissionFields(entry.unixPermissions);
        if (permissionFields.length) {
            const permissions = document.createElement('section');
            const heading = document.createElement('h3');
            heading.textContent = 'Permissions';
            const modes = document.createElement('dl');
            propertyFields(modes, permissionFields);
            permissions.append(heading, modes);
            if (windows && entry.windowsAccess && !entry.isSymlink && !entry.isLossy && /^[A-Za-z]:[\\/].+/.test(entry.path)) {
                const edit = document.createElement('button');
                edit.type = 'button';
                edit.textContent = 'Edit permissions…';
                const message = document.createElement('p');
                message.setAttribute('role', 'status');
                const refreshAccess = async () => {
                    if (!modes.isConnected) return;
                    try {
                        const updated = await invoke('entry_properties', { path: entry.path });
                        propertyFields(modes, windowsFields(updated.windowsAccess));
                    } catch (error) {
                        message.textContent = error?.message || String(error);
                    }
                };
                edit.addEventListener('click', async () => {
                    edit.disabled = true;
                    message.textContent = '';
                    try {
                        await invoke('edit_windows_permissions', { path: entry.path });
                        // The Shell may return while its property sheet still owns focus.
                        if (document.hasFocus()) await refreshAccess();
                        else window.addEventListener('focus', refreshAccess, { once: true });
                    } catch (error) {
                        message.textContent = error?.message || String(error);
                    } finally {
                        edit.disabled = false;
                    }
                });
                permissions.append(edit, message);
            }
            if (entry.unixPermissions && !entry.isDirectory && !entry.isSymlink && !entry.isLossy && validSessionPath(entry.path)) {
                const label = document.createElement('label');
                const toggle = document.createElement('input');
                const message = document.createElement('p');
                message.setAttribute('role', 'status');
                toggle.type = 'checkbox';
                let executable = Boolean(entry.unixPermissions.mode & 0o111);
                toggle.checked = executable;
                toggle.addEventListener('change', async () => {
                    toggle.disabled = true;
                    message.textContent = '';
                    try {
                        const updated = await invoke('set_entry_executable', { path: entry.path, executable: toggle.checked });
                        entry.unixPermissions = updated.unixPermissions;
                        executable = Boolean(updated.unixPermissions.mode & 0o111);
                        propertyFields(modes, unixPermissionFields(updated.unixPermissions));
                    } catch (error) {
                        message.textContent = `Could not change permissions: ${error?.message || String(error)}`;
                    } finally {
                        toggle.checked = executable;
                        toggle.disabled = false;
                    }
                });
                label.append(toggle, 'Allow executing file as program');
                permissions.append(label, message);
            }
            status.replaceWith(basic, permissions);
        } else {
            status.replaceWith(basic);
        }
        void scanFolderSizes();
        if (entry.isDirectory) {
            const reason = folderSizeUnavailable(entry);
            if (reason) {
                contents.textContent = reason;
            } else {
                try {
                    const { files, folders } = await invoke('folder_contents', { path: entry.path });
                    const total = folders + files;
                    const count = (value, name) => `${value.toLocaleString()} ${name}${value === 1 ? '' : 's'}`;
                    contents.textContent = `${count(folders, 'folder')}, ${count(files, 'file')} (${count(total, 'item')})`;
                } catch (error) {
                    contents.textContent = error?.code === 'timedOut' ? error.message : 'Unknown';
                    if (error?.code === 'timedOut' && content.isConnected) showMessage(error.message, 'error');
                }
            }
        }
    } catch (error) {
        status.classList.remove('tauri-loading');
        status.textContent = String(error?.message || error);
        if (error?.code === 'timedOut' && content.isConnected) showMessage(error.message, 'error');
    }
}

function showProperties() {
    const source = activeTab();
    if (propertiesButton.disabled || document.querySelector('dialog[open]')) return;
    if (tabs.length >= MAX_TABS) { showMessage(`At most ${MAX_TABS} tabs can be open.`, 'notice'); return; }
    const selected = new Set(source.selected);
    const byPath = new Map(source.entries.filter(entry => selected.has(entry.path)).map(entry => [entry.path, entry]));
    const entries = source.visiblePaths.filter(path => byPath.has(path)).map(path => byPath.get(path));
    const panel = document.createElement('section');
    panel.className = 'tauri-properties-view';
    panel.setAttribute('aria-label', 'Properties');
    const heading = document.createElement('h2');
    heading.textContent = 'Properties';
    panel.append(heading);

    rememberView();
    const tab = newTab(PROPERTIES_LOCATION);
    tab.status = 'ready';
    tab.propertiesView = panel;
    tabs.push(tab);
    activeTabId = tab.id;
    renderActiveTab();
    focusActiveTab();
    for (const entry of entries.length ? entries : [null]) {
        const content = document.createElement('article');
        content.className = 'tauri-properties-body';
        panel.append(content);
        void renderProperties(content, entry, source.path);
    }
}

function updateViewControls() {
    const hiddenLabel = showHidden ? 'Hide Hidden Files' : 'Show Hidden Files';
    hiddenToggle.title = hiddenLabel;
    hiddenToggle.setAttribute('aria-label', hiddenLabel);
    hiddenToggle.setAttribute('aria-pressed', String(showHidden));
    hiddenToggle.firstElementChild.className = `bi ${showHidden ? 'bi-eye-slash' : 'bi-eye'}`;
    const viewLabel = viewMode === 'grid' ? 'List View' : 'Grid View';
    viewToggle.title = viewLabel;
    viewToggle.setAttribute('aria-label', viewLabel);
    viewToggle.firstElementChild.className = `bi ${viewMode === 'grid' ? 'bi-list' : 'bi-grid'}`;
    groupSelect.value = groupMode;
    sortSelect.value = `${sortBy}:${sortDirection}`;
}

function setViewMode(mode, persist = true) {
    viewMode = mode;
    updateViewControls();
    renderActiveTab();
    if (persist) savePreference(preferenceKeys.view, mode);
}

function setGroupMode(mode, persist = true) {
    groupMode = mode;
    updateViewControls();
    renderActiveTab();
    if (persist) savePreference(preferenceKeys.group, mode);
}

function setSortMode(field, direction, persist = true) {
    sortBy = field;
    sortDirection = direction;
    updateViewControls();
    renderActiveTab();
    if (persist) savePreference(preferenceKeys.sort, `${field}:${direction}`);
}

function setShowHidden(visible, persist = true) {
    showHidden = visible;
    updateViewControls();
    const tab = activeTab();
    if (tab?.search && tab.search.showHidden !== visible) void runSearch(tab, tab.search.query, tab.search.options);
    else renderActiveTab();
    if (persist) savePreference(preferenceKeys.hidden, String(visible));
}

function sortValue(entry) {
    if (sortBy === 'size' && (entry.isDirectory || entry.isDir)) {
        return folderSizeResults.get(entry)?.bytes;
    }
    return entry[sortBy];
}

function sortFiles(files) {
    return [...files].sort((left, right) => {
        const leftDirectory = !!(left.isDirectory || left.isDir);
        const rightDirectory = !!(right.isDirectory || right.isDir);
        if (leftDirectory !== rightDirectory) return leftDirectory ? -1 : 1;
        const leftHidden = left.name.startsWith('.');
        const rightHidden = right.name.startsWith('.');
        if (leftHidden !== rightHidden) return leftHidden ? 1 : -1;
        let result;
        if (['name', 'location', 'type'].includes(sortBy)) {
            const key = sortBy === 'type' ? 'contentType' : sortBy;
            result = (left[key] || '').localeCompare(right[key] || '');
        } else {
            const leftValue = sortValue(left);
            const rightValue = sortValue(right);
            const leftKnown = Number.isFinite(leftValue);
            const rightKnown = Number.isFinite(rightValue);
            if (leftKnown !== rightKnown) return leftKnown ? -1 : 1;
            result = leftKnown ? leftValue - rightValue : 0;
        }
        return sortDirection === 'asc' ? result : -result;
    });
}

let dismissColumnMenu;

function setVisibleColumns(mode, controls) {
    const selected = [...controls.querySelectorAll('input:checked')].map(input => input.value);
    if (mode === 'list') {
        const ordered = listColumns.filter(key => selected.includes(key));
        ordered.push(...selected.filter(key => !ordered.includes(key)));
        applyListColumns(ordered, controls.id === 'col_context_menu');
        return;
    }
    gridColumns = selected;
    rememberView();
    applyViewPreferences();
    renderActiveTab();
    savePreference(preferenceKeys.gridColumns, JSON.stringify(selected));
}

function applyListColumns(keys, keepColumnMenu = false) {
    listColumns = keys;
    rememberView();
    applyViewPreferences();
    renderActiveTab({ keepColumnMenu });
    savePreference(preferenceKeys.listColumns, JSON.stringify(keys));
}

function moveListColumn(field, target) {
    const index = listColumns.indexOf(field);
    if (index < 1 || target < 1 || target >= listColumns.length || index === target) return;
    const reordered = [...listColumns];
    reordered.splice(index, 1);
    reordered.splice(target, 0, field);
    applyListColumns(reordered);
}

function openColumnMenu(event, header) {
    const keyboard = event.type === 'keydown';
    event.preventDefault();
    event.stopPropagation();
    closeFileMenu(false);
    dismissColumnMenu?.();

    const opener = event.target;
    const listing = header.closest('.tauri-network-discovered') || main;
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    const menu = document.createElement('div');
    menu.id = 'col_context_menu';
    menu.className = 'col_context_menu';
    menu.setAttribute('role', 'group');
    menu.setAttribute('aria-labelledby', 'column-menu-title');
    const title = document.createElement('div');
    title.id = 'column-menu-title';
    title.className = 'col_context_menu_title';
    title.textContent = 'Show columns';
    menu.append(title);

    for (const { key, label } of columns) {
        const row = document.createElement('label');
        row.className = 'col_context_menu_item';
        const input = document.createElement('input');
        input.type = 'checkbox';
        input.value = key;
        input.checked = listColumns.includes(key);
        input.disabled = key === 'name';
        const text = document.createElement('span');
        text.textContent = label;
        row.append(input, text);
        menu.append(row);
    }
    const field = opener.closest('[data-column]')?.dataset.column;
    const index = listColumns.indexOf(field);
    if (index > 0) {
        for (const [label, offset] of [['Move column left', -1], ['Move column right', 1]]) {
            const target = index + offset;
            const button = document.createElement('button');
            button.type = 'button';
            button.textContent = label;
            button.disabled = target < 1 || target >= listColumns.length;
            button.addEventListener('click', () => {
                moveListColumn(field, target);
                listing.querySelector(`.tauri-list-header [data-column="${field}"]`)?.focus();
            });
            menu.append(button);
        }
    }
    menu.addEventListener('change', () => setVisibleColumns('list', menu));
    document.body.append(menu);
    const bounds = opener.getBoundingClientRect();
    const x = keyboard ? bounds.left : event.clientX;
    const y = keyboard ? bounds.bottom : event.clientY;
    menu.style.left = `${Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 8))}px`;
    menu.style.top = `${Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 8))}px`;

    dismissColumnMenu = (restoreFocus = false) => {
        listeners.abort();
        menu.remove();
        dismissColumnMenu = undefined;
        if (restoreFocus) {
            const target = header.isConnected && opener.matches('button')
                ? opener : listing.querySelector('.tauri-sort-heading');
            target?.focus({ preventScroll: true });
        }
    };
    document.addEventListener('pointerdown', event => {
        if (!menu.contains(event.target)) dismissColumnMenu();
    }, options);
    document.addEventListener('focusin', event => {
        if (!menu.contains(event.target)) dismissColumnMenu();
    }, options);
    menu.addEventListener('keydown', event => {
        if (event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        dismissColumnMenu(true);
    });
    if (!keyboard) menu.addEventListener('mouseleave', () => dismissColumnMenu(true));
    menu.querySelector('input:enabled').focus({ preventScroll: true });
}

function makeListHeader() {
    const header = document.createElement('div');
    header.className = 'tauri-list-header';
    let draggedColumn;
    const clearColumnDrop = () => header.querySelector('[data-column-drop]')?.removeAttribute('data-column-drop');
    const columnInsertion = (target, before) => {
        const sourceIndex = listColumns.indexOf(draggedColumn.dataset.column);
        const targetIndex = listColumns.indexOf(target.dataset.column);
        return targetIndex + Number(!before) - Number(sourceIndex < targetIndex);
    };
    header.addEventListener('dragstart', event => {
        const heading = event.target.closest('[draggable="true"][data-column]');
        if (!heading) return;
        draggedColumn = heading;
        heading.classList.add('tauri-column-drag-preview');
        event.dataTransfer.effectAllowed = 'move';
        event.dataTransfer.setData('application/x-sfm-list-column', heading.dataset.column);
        const bounds = heading.getBoundingClientRect();
        event.dataTransfer.setDragImage(heading, event.clientX - bounds.left, event.clientY - bounds.top);
    });
    header.addEventListener('dragend', () => {
        clearColumnDrop();
        draggedColumn?.classList.remove('tauri-column-drag-preview');
        draggedColumn = null;
    });
    header.addEventListener('dragover', event => {
        const target = event.target.closest('[draggable="true"][data-column]');
        clearColumnDrop();
        if (!draggedColumn || !target || target === draggedColumn) return;
        const bounds = target.getBoundingClientRect();
        const isLeftHalf = event.clientX < bounds.left + bounds.width / 2;
        const before = isLeftHalf !== (getComputedStyle(header).direction === 'rtl');
        if (columnInsertion(target, before) === listColumns.indexOf(draggedColumn.dataset.column)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = 'move';
        target.dataset.columnDrop = before ? 'before' : 'after';
    });
    header.addEventListener('dragleave', event => {
        const target = event.target.closest('[data-column-drop]');
        if (target && !target.contains(event.relatedTarget)) target.removeAttribute('data-column-drop');
    });
    header.addEventListener('drop', event => {
        const target = event.target.closest('[data-column-drop]');
        if (!draggedColumn || !target) return;
        event.preventDefault();
        const field = draggedColumn.dataset.column;
        const before = target.dataset.columnDrop === 'before';
        const insertion = columnInsertion(target, before);
        clearColumnDrop();
        draggedColumn.classList.remove('tauri-column-drag-preview');
        draggedColumn = null;
        moveListColumn(field, insertion);
        const label = key => columns.find(column => column.key === key).label;
        showMessage(`Moved ${label(field)} ${before ? 'before' : 'after'} ${label(target.dataset.column)}.`, 'success');
    });
    header.addEventListener('contextmenu', event => openColumnMenu(event, header));
    header.addEventListener('keydown', event => {
        if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
            openColumnMenu(event, header);
        }
    });
    for (const { label, key: field } of listColumns.map(key => columns.find(column => column.key === key))) {
        if (!sortOptions.includes(`${field}:asc`)) {
            const heading = document.createElement('span');
            heading.textContent = label;
            heading.dataset.column = field;
            heading.tabIndex = 0;
            heading.draggable = true;
            header.append(heading);
            continue;
        }
        const column = document.createElement('button');
        column.className = 'tauri-sort-heading';
        column.dataset.column = field;
        column.draggable = field !== 'name';
        column.type = 'button';
        column.textContent = label;
        column.setAttribute('aria-label', `Sort by ${label}${sortBy === field ? `, ${sortDirection === 'asc' ? 'ascending' : 'descending'}` : ''}`);
        if (sortBy === field) {
            const indicator = document.createElement('i');
            indicator.className = `bi ${sortDirection === 'asc' ? 'bi-caret-up-fill' : 'bi-caret-down-fill'}`;
            indicator.setAttribute('aria-hidden', 'true');
            column.append(indicator);
        }
        column.addEventListener('click', () => setSortMode(field, sortBy === field && sortDirection === 'asc' ? 'desc' : 'asc'));
        header.append(column);
    }
    for (const heading of header.querySelectorAll('[draggable="true"]')) {
        const grip = document.createElement('i');
        grip.className = 'bi bi-grip-vertical tauri-column-grip';
        grip.setAttribute('aria-hidden', 'true');
        heading.append(grip);
    }
    return header;
}

function renderActiveTab({ reuseEntries, preserveStatus = false, keepFileMenu = false, keepColumnMenu = false } = {}) {
    if (!keepColumnMenu) dismissColumnMenu?.();
    if (!keepFileMenu) closeFileMenu();
    directoryWatch?.sync();
    if (renameSession) queueMicrotask(positionRenameEditor);
    const hadFileFocus = !!document.activeElement?.closest('.tauri-entry');
    virtualView = null;
    const tab = activeTab();
    syncSearchControls(tab);
    if (currentDiskPath() !== navigationDiskPath) reconcileDeviceSpaceProbes();
    main.classList.toggle('tauri-search-results', Boolean(tab?.search));
    const oldCards = reuseEntries ? [...main.querySelectorAll('.tauri-entry')] : [];
    const reusableCards = new Map(oldCards.filter(card => reuseEntries.has(card.dataset.path))
        .map(card => [card.dataset.path, card]));
    const previousListing = reuseEntries ? main.querySelector('.tauri-directory') : null;
    if (!reuseEntries) {
        backButton.disabled = !tab || tab.historyIndex <= 0;
        forwardButton.disabled = !tab || tab.historyIndex >= tab.history.length - 1;
        upButton.disabled = !canNavigateUp(tab);
        main.setAttribute('aria-busy', String(tab?.status === 'loading'));
        renderTabs();
        renderSidebar();
        if (!tab) {
            renderState('No folder open');
            return;
        }

        if (locationEditTab !== tab.id) hideLocationInput();
        if (locationEditTab === null) locationInput.value = tab.path;
        filterInput.dataset.placeholder = `Filter ${tab.path.split(/[\\/]+/).filter(Boolean).at(-1) || 'Root'}`;
        if (filterInput.textContent !== tab.filter) filterInput.textContent = tab.filter;
        filterInput.classList.toggle('active', !!tab.filter || document.activeElement === filterInput);
        renderBreadcrumbs(tab.path);
    }
    updateActionButtons();
    if (tab.path === PROPERTIES_LOCATION && tab.propertiesView) {
        if (main.firstElementChild !== tab.propertiesView) {
            nativeIconObserver?.disconnect();
            disconnectPreviews();
            disconnectFolderSizeCards();
            main.replaceChildren(tab.propertiesView);
            main.scrollTop = tab.scrollTop;
            for (const status of tab.propertiesView.querySelectorAll('[role="status"]')) {
                if (folderSizeTargets.has(status)) folderSizeQueue.add(status);
            }
            void scanFolderSizes();
        }
        if (!preserveStatus) showMessage('');
        return;
    }
    if (tab.path === NETWORK_LOCATION && tab.status === 'ready') {
        if (main.firstElementChild !== networkView) {
            nativeIconObserver?.disconnect();
            disconnectPreviews();
            disconnectFolderSizeCards();
            renderNetworkShares();
            main.replaceChildren(networkView);
            main.scrollTop = tab.scrollTop;
        }
        renderNetworkBrowse();
        if (!preserveStatus) showMessage('');
        return;
    }
    if (tab.path === SETTINGS_LOCATION && tab.status === 'ready') {
        settingsView.querySelector('[name="view"]').value = viewMode;
        settingsView.querySelector('[name="sort"]').value = sortBy;
        settingsView.querySelector('[name="direction"]').value = sortDirection;
        settingsView.querySelector('[name="group"]').value = groupMode;
        settingsView.querySelector('[name="hidden"]').checked = showHidden;
        for (const [key, value] of Object.entries(extraPreferences)) {
            settingsView.querySelector(`[name="${key}"]`).checked = value;
        }
        settingsView.querySelector('.tauri-grid-columns').hidden = viewMode !== 'grid';
        settingsView.querySelector('.tauri-list-columns').hidden = viewMode !== 'list';
        if (main.firstElementChild !== settingsView) {
            nativeIconObserver?.disconnect();
            disconnectPreviews();
            disconnectFolderSizeCards();
            main.replaceChildren(settingsView);
            main.scrollTop = tab.scrollTop;
        }
        if (!preserveStatus) showMessage('');
        return;
    }
    const viewKey = JSON.stringify([tab.requestId, tab.filter, showHidden, viewMode, groupMode,
        sortBy, sortDirection, extraPreferences.remoteSizes, gridColumns, listColumns, viewMode === 'grid' ? gridIconSize : listIconSize]);
    const savedView = tab.renderedView;
    if (tab.status === 'ready' && savedView?.key === viewKey && savedView.entries === tab.entries) {
        virtualView = savedView.virtualView;
        if (main.lastElementChild !== savedView.element) {
            nativeIconObserver?.disconnect();
            disconnectPreviews();
            disconnectFolderSizeCards();
            main.replaceChildren(savedView.element);
            for (const wrap of main.querySelectorAll('.tauri-icon-wrap')) {
                if (previewTargets.has(wrap) && !wrap.querySelector('.tauri-image-preview')) previewObserver?.observe(wrap);
                if (nativeIconTargets.has(wrap)) nativeIconObserver?.observe(wrap);
            }
            for (const size of main.querySelectorAll('.tauri-entry, [data-column="size"]')) {
                if (folderSizeTargets.has(size)) folderSizeObserver.observe(size);
            }
        }
        if (dashboardOverview.parentElement !== main) showDashboardOverview(tab);
        main.scrollTop = layoutVirtualRows(tab.scrollTop);
        renderVirtualRows();
        updateSelection(tab);
        updateCutMarkers();
        if (!preserveStatus) showListingStatus(tab);
        return;
    }
    if (!reuseEntries) {
        nativeIconObserver?.disconnect();
        disconnectPreviews();
        disconnectFolderSizeCards();
    }
    tab.renderedView = null;
    if (tab.status === 'loading') {
        if (tab.waitingForPhone) {
            renderState('Waiting for phone storage', MTP_STORAGE_HINT, '', true);
            showMessage('Waiting for phone storage…', 'pending');
        } else {
            renderState('Loading folder', tab.path, '', true);
            showMessage(`Loading ${tab.path}...`, 'pending');
        }
        return;
    }
    if (tab.status === 'error') {
        renderState('Could not open this folder', tab.error, tab.path);
        showMessage(`Could not open ${tab.path}: ${tab.error}`, 'error');
        return;
    }
    if (tab.status === 'network-disconnected') {
        const path = tab.path;
        const requestId = tab.requestId;
        renderState('Saved network connection', tab.error || path);
        const open = document.createElement('button');
        open.type = 'button';
        open.className = 'tauri-state-retry';
        open.textContent = 'Connect';
        open.addEventListener('click', async () => {
            open.disabled = true;
            try {
                const endpoint = providerURL(windowsSmbInput(path));
                if (!mountedNetworkLocation(endpoint)) await connectSavedProfile(tab.savedNetworkAddress);
                if (ownsRequest(tab, path, requestId)) {
                    await loadDirectory(tab, path, { addHistory: false, historyIndex: tab.historyIndex });
                }
            } catch (error) {
                if (!ownsRequest(tab, path, requestId)) return;
                tab.error = `Could not connect: ${error?.message || String(error)}`;
                if (activeTab() === tab) renderActiveTab();
            } finally {
                open.disabled = false;
            }
        });
        main.firstElementChild.append(open);
        if (!preserveStatus) showMessage('');
        return;
    }
    if (tab.status === 'device-unavailable') {
        renderState('Device unavailable', 'Reconnect the device or open another location.', tab.path);
        if (!preserveStatus) showListingStatus(tab);
        return;
    }
    const filter = tab.filter.toLocaleLowerCase();
    const visibleEntries = tab.entries.filter(entry =>
        (showHidden || !entry.isHidden) && entry.name.toLocaleLowerCase().includes(filter)
    );
    const groups = groupMode === 'None'
        ? [{ files: sortFiles(visibleEntries) }]
        : (groupFiles(visibleEntries, groupMode) || []).map(group => ({
            label: group.label, files: sortFiles(group.files)
        }));
    const orderedEntries = groups.flatMap(group => group.files);
    tab.visiblePaths = orderedEntries.map(entry => entry.path);
    const visiblePaths = new Set(tab.visiblePaths);
    if (!visiblePaths.has(tab.focusedPath)) tab.focusedPath = null;
    if (!visiblePaths.has(tab.selectionAnchor)) tab.selectionAnchor = null;
    tab.selected.forEach(path => {
        if (!visiblePaths.has(path)) tab.selected.delete(path);
    });
    updateActionButtons();
    if (tab.entries.length === 0 && tab.failures.length > 0) {
        renderState(
            'No entries could be read',
            `${tab.failures.length} item(s) failed. ${tab.failures[0].path}: ${tab.failures[0].message}`,
            tab.path
        );
    } else if (tab.entries.length === 0) {
        if (tab.search) renderState(tab.search.running ? 'Searching…' : 'No matches', tab.path, '', tab.search.running);
        else if (tab.path === RECENT_LOCATION) renderState('No recent files');
        else if (tab.path === DASHBOARD_LOCATION) renderState('No items in Dashboard');
        else if (isMtpRoot(tab.path)) renderState('Phone storage unavailable', MTP_STORAGE_HINT, tab.path);
        else renderState('This folder is empty', tab.path);
    } else if (visibleEntries.length === 0 && tab.failures.length === 0) {
        renderState(!filter && !showHidden ? 'This folder contains only hidden items' : 'No matching items');
    } else {
        const listing = document.createElement('div');
        const viewClass = viewMode === 'grid' ? 'grid_view grid3' : 'list_view';
        listing.className = `tauri-directory ${groupMode === 'None' ? viewClass : 'tauri-grouped'}`;
        listing.dataset.view = viewMode;
        if (tab.failures.length > 0) {
            const warning = document.createElement('div');
            warning.className = 'tauri-partial-warning';
            warning.setAttribute('role', 'status');
            warning.textContent = `${tab.failures.length} item(s) could not be read. First: ${tab.failures[0].path}: ${tab.failures[0].message}`;
            listing.append(warning);
        }
        if (viewMode === 'list') listing.append(makeListHeader());
        if (orderedEntries.length >= VIRTUAL_THRESHOLD) {
            const grid = viewMode === 'grid';
            const rowHeight = grid
                ? Math.max(76, Number(gridIconSize) + 18, gridColumns.length * 16 + 18)
                : Math.max(34, Number(listIconSize) + 10);
            virtualView = {
                tab, grid, header: listing.querySelector('.tauri-list-header'),
                entries: orderedEntries, rowHeight, cards: new Map(), sections: []
            };
        }
        const appendEntries = (parent, files) => {
            if (!virtualView) {
                for (const entry of files) {
                    const card = reusableCards.get(entry.path) || makeEntry(entry, tab);
                    card.style.removeProperty('top');
                    card.style.removeProperty('inset-inline-start');
                    parent.append(card);
                }
                return;
            }
            const rows = document.createElement('div');
            rows.className = 'tauri-virtual-rows';
            rows.style.setProperty('--virtual-row-height', `${virtualView.rowHeight}px`);
            const start = virtualView.sections.at(-1)?.end ?? 0;
            virtualView.sections.push({ rows, start, end: start + files.length });
            parent.append(rows);
        };
        if (groupMode !== 'None') {
            for (const group of groups) {
                const section = document.createElement('section');
                section.className = 'tauri-group';
                const heading = document.createElement('h2');
                heading.className = 'tauri-group-heading';
                heading.textContent = group.label;
                const items = document.createElement('div');
                items.className = `tauri-group-items ${viewClass}`;
                appendEntries(items, group.files);
                section.append(heading, items);
                listing.append(section);
            }
        } else if (!previousListing || virtualView) {
            appendEntries(listing, orderedEntries);
        }
        if (previousListing && groupMode === 'None' && !virtualView) {
            const children = [...listing.children].map(child => child.matches('.tauri-list-header')
                ? previousListing.querySelector('.tauri-list-header') || child : child);
            for (const entry of orderedEntries) {
                const card = reusableCards.get(entry.path) || makeEntry(entry, tab);
                card.style.removeProperty('top');
                card.style.removeProperty('inset-inline-start');
                children.push(card);
            }
            const retained = new Set(children);
            for (const child of [...previousListing.children]) {
                if (!retained.has(child)) child.remove();
            }
            for (const [index, child] of children.entries()) {
                const current = previousListing.children[index];
                if (current !== child) previousListing.insertBefore(child, current || null);
            }
        } else if (previousListing) {
            previousListing.replaceChildren(...listing.childNodes);
        } else {
            main.replaceChildren(listing);
        }
    }
    tab.renderedView = { key: viewKey, entries: tab.entries, element: main.lastElementChild, virtualView };
    showDashboardOverview(tab);
    main.scrollTop = layoutVirtualRows(tab.scrollTop);
    renderVirtualRows(reusableCards);
    if (reuseEntries && !virtualView) {
        const tabStop = tab.focusedPath || tab.visiblePaths[0];
        for (const card of main.querySelectorAll('.tauri-entry')) card.tabIndex = card.dataset.path === tabStop ? 0 : -1;
    }
    for (const card of oldCards) {
        if (card.isConnected) continue;
        const icon = card.querySelector('.tauri-icon-wrap');
        unobservePreview(icon);
        nativeIconObserver?.unobserve(icon);
        unobserveFolderSizeCard(card);
    }
    if (hadFileFocus) {
        const focused = Array.from(main.querySelectorAll('.tauri-entry')).find(card => card.dataset.path === tab.focusedPath);
        (focused || main).focus({ preventScroll: true });
    }
    if (!preserveStatus) showListingStatus(tab);
}

function isMtpRoot(path) {
    return /\/\.?gvfs\/mtp:host=[^/]+\/?$/i.test(path);
}

async function loadDirectory(tab, path, options = {}) {
    closeSearch(tab);
    tab.savedNetworkAddress = null;
    const { addHistory = true, historyIndex = null, restore = false, fallbackNotice = '',
        preserveOnError = false, resetFilter = false } = options;
    if (isOnUnavailableDevice(path)) {
        if (path !== tab.path && tab.status === 'ready') {
            if (activeTab() === tab) showMessage('Device unavailable', 'error');
            return;
        }
        tab.path = path;
        markDeviceUnavailable(tab);
        if (activeTab() === tab) renderActiveTab();
        return;
    }
    const previous = preserveOnError && (tab.status === 'ready' ? {
        path: tab.path, filter: tab.filter, scrollTop: tab.scrollTop, selected: new Set(tab.selected),
        selectionAnchor: tab.selectionAnchor, focusedPath: tab.focusedPath, restoreNotice: tab.restoreNotice
    } : tab.navigationFallback);
    tab.navigationFallback = previous || null;
    if (resetFilter) tab.filter = '';
    tab.restoreNotice = fallbackNotice;
    const requestId = ++tab.requestId;
    if (tab.path !== path) {
        tab.selected.clear();
        tab.selectionAnchor = null;
        tab.focusedPath = null;
        tab.scrollTop = 0;
    }
    tab.path = path;
    tab.status = 'loading';
    directoryWatch?.sync();
    tab.error = '';
    tab.waitingForPhone = false;
    if (tab.id === activeTabId) renderActiveTab();

    try {
        if (directoryWatch?.beforeRead && validBrowsePath(path)) {
            await directoryWatch.beforeRead();
            if (tab.requestId !== requestId) return;
        }
        let listing = path === DASHBOARD_LOCATION ? await dashboardListing()
            : path === RECENT_LOCATION ? await invoke('list_recent')
            : isUtilityLocation(path) ? { entries: [], failures: [] } : await invoke('list_directory', { path });
        if (tab.requestId !== requestId) return;
        if (isMtpRoot(path) && !listing.entries.length && !listing.failures.length) {
            tab.waitingForPhone = true;
            if (tab.id === activeTabId) renderActiveTab();
            for (const delay of MTP_STORAGE_RETRIES) {
                await new Promise(resolve => setTimeout(resolve, delay));
                if (!ownsRequest(tab, path, requestId)) return;
                listing = await invoke('list_directory', { path });
                if (!ownsRequest(tab, path, requestId)) return;
                if (listing.entries.length || listing.failures.length) break;
            }
        }
        tab.waitingForPhone = false;
        const generation = ++previewGeneration;
        tab.entries = listing.entries.map(entry => ({ ...entry, previewGeneration: generation }));
        tab.failures = listing.failures;
        tab.filesystemCapabilities = listing.capabilities;
        tab.status = 'ready';
        if (path !== PROPERTIES_LOCATION) tab.propertiesView = null;
        tab.navigationFallback = null;

        if (addHistory && tab.history[tab.historyIndex] !== path) {
            tab.history.splice(tab.historyIndex + 1);
            tab.history.push(path);
            if (tab.history.length > MAX_HISTORY) tab.history.splice(0, tab.history.length - MAX_HISTORY);
            tab.historyIndex = tab.history.length - 1;
        } else if (historyIndex !== null) {
            tab.historyIndex = historyIndex;
        }
        tab.saved = { path, history: [...tab.history], historyIndex: tab.historyIndex };
        if (tab.id === activeTabId) renderActiveTab();
        saveSession();
        if (path === DASHBOARD_LOCATION || path === RECENT_LOCATION) {
            loadDeferredRecent(listing.deferred, [[tab, requestId]], path);
        }
    } catch (error) {
        if (tab.requestId !== requestId) return;
        tab.waitingForPhone = false;
        const fallback = tab.navigationFallback;
        tab.navigationFallback = null;
        const errorText = error?.message || String(error);
        if (restore && path !== homePath) {
            tab.history = [];
            tab.historyIndex = -1;
            tab.filter = '';
            const reason = error?.code === 'timedOut' ? `${errorText}. ` : '';
            return loadDirectory(tab, homePath, { fallbackNotice: `${reason}Saved folder ${path} is unavailable; opened Home instead.` });
        }
        tab.error = errorText;
        tab.status = fallback ? 'ready' : 'error';
        if (fallback) Object.assign(tab, fallback);
        if (tab.id === activeTabId) {
            renderActiveTab();
            if (fallback) showMessage(`Could not open ${path}: ${tab.error}`, 'error');
        }
        if (fallback) saveSession();
        else directoryWatch?.sync();
    }
}

function syncSearchControls(tab) {
    searchForm.hidden = !tab?.searchPanel;
    findButton.setAttribute('aria-expanded', String(!searchForm.hidden));
    const search = tab?.search;
    searchStatus.classList.toggle('tauri-loading', Boolean(search?.running && !search.error && !tab.searchValidation));
    searchSubmit.disabled = Boolean(search?.running);
    searchStop.hidden = !search?.running;
    searchStop.disabled = !search?.running;
    const expanded = Boolean(tab?.searchOptionsExpanded);
    searchFilters.hidden = !expanded;
    searchOptionsToggle.setAttribute('aria-expanded', String(expanded));
    searchOptionsToggle.textContent = expanded ? 'Fewer options' : 'More options';
    const owner = tab?.searchPanel ? String(tab.id) : '';
    if (searchForm.dataset.tabId !== owner) {
        searchForm.dataset.tabId = owner;
        searchForm.reset();
        for (const [name, value] of Object.entries(tab?.searchDraft || {})) {
            searchForm.elements.namedItem(name).value = value;
        }
    }
    if (tab?.searchValidation) {
        searchStatus.textContent = tab.searchValidation;
    } else if (!search) {
        searchStatus.textContent = 'Enter a search term and press Enter or click Search.';
    } else {
        const { running, stopped, skipped, limited, error } = search;
        const visible = tab.entries.filter(entry => (showHidden || !entry.isHidden)
            && entry.name.toLocaleLowerCase().includes(tab.filter.toLocaleLowerCase())).length;
        const count = `${visible} result${visible === 1 ? '' : 's'}`;
        const status = running ? `Searching in ${tab.path}… ${count}`
            : stopped ? `Search stopped. ${count}.` : `${count} in search location.`;
        searchStatus.textContent = error ? `Search failed: ${error}`
            : `${status}${skipped ? ` ${skipped} could not be searched.` : ''}${limited ? ' Search limit reached.' : ''}`;
    }
}

function showSearch() {
    const tab = activeTab();
    if (!tab || !validBrowsePath(tab.path) || !canActivateEntry(tab)) return;
    tab.searchPanel = true;
    syncSearchControls(tab);
    searchQuery.focus();
    searchQuery.select();
}

function stopSearch(search) {
    if (!search?.running) return;
    search.running = false;
    search.stopped = true;
    if (search.id !== null) void invoke('cancel_search', { id: search.id }).catch(() => {});
}

function closeSearch(tab) {
    tab.searchPanel = false;
    tab.searchDraft = null;
    tab.searchOptionsExpanded = false;
    tab.searchValidation = '';
    if (!tab.search) return;
    stopSearch(tab.search);
    const base = tab.search.base;
    tab.search = null;
    Object.assign(tab, base);
}

async function runSearch(tab, query, options) {
    tab.searchValidation = '';
    rememberView();
    const base = tab.search?.base || {
        entries: tab.entries, failures: tab.failures, selected: tab.selected,
        visiblePaths: tab.visiblePaths, selectionAnchor: tab.selectionAnchor,
        focusedPath: tab.focusedPath, scrollTop: tab.scrollTop, filter: tab.filter,
        renderedView: tab.renderedView
    };
    stopSearch(tab.search);
    const search = { base, query, options, showHidden, id: null, running: true, stopped: false, skipped: 0, limited: false, error: '' };
    tab.search = search;
    Object.assign(tab, {
        entries: [], failures: [], visiblePaths: [], selected: new Set(),
        selectionAnchor: null, focusedPath: null, scrollTop: 0, filter: '', renderedView: null
    });
    renderActiveTab();
    const current = () => tabs.includes(tab) && tab.search === search && search.running;
    try {
        search.id = await invoke('start_search', { path: tab.path, query, showHidden: search.showHidden, options });
        if (!current()) {
            await invoke('cancel_search', { id: search.id });
            return;
        }
        while (current()) {
            const page = await invoke('next_search', { id: search.id });
            if (!current()) return;
            search.skipped = page.skipped;
            search.limited = page.limited;
            search.running = !page.done;
            patchTransferEntries(tab, new Set(), page.entries, [], { searchPage: true });
            if (page.done && activeTab() === tab) {
                if (!tab.entries.length) renderActiveTab();
                syncSearchControls(tab);
                showListingStatus(tab);
            }
        }
    } catch (error) {
        if (!current()) return;
        stopSearch(search);
        search.error = error?.message || String(error);
        if (activeTab() === tab) {
            syncSearchControls(tab);
            if (error?.code === 'timedOut') showMessage(search.error, 'error');
            else showListingStatus(tab);
        }
    }
}

searchForm.addEventListener('input', () => {
    const tab = activeTab();
    if (tab) tab.searchDraft = Object.fromEntries(new FormData(searchForm));
});
searchOptionsToggle.addEventListener('click', () => {
    const tab = activeTab();
    if (!tab) return;
    tab.searchOptionsExpanded = !tab.searchOptionsExpanded;
    syncSearchControls(tab);
});
searchForm.addEventListener('submit', event => {
    event.preventDefault();
    const tab = activeTab();
    const query = searchQuery.value.trim();
    if (!query || !tab || !canActivateEntry(tab) || tab.search?.running) return;
    const fields = searchForm.elements;
    const number = name => fields.namedItem(name).value === '' ? null : fields.namedItem(name).valueAsNumber;
    const date = name => {
        const value = fields.namedItem(name).value;
        return value === '' ? null : Math.floor(new Date(value).getTime() / 1000);
    };
    const options = {
        minSize: number('minSize'), maxSize: number('maxSize'),
        modifiedFrom: date('modifiedFrom'), modifiedTo: date('modifiedTo'), folderDepth: number('folderDepth')
    };
    if ([options.minSize, options.maxSize].some(value => value !== null && !Number.isSafeInteger(value))) {
        tab.searchValidation = 'Enter a whole size in bytes within the supported range.';
    } else if (options.minSize !== null && options.maxSize !== null && options.minSize > options.maxSize) {
        tab.searchValidation = 'Minimum size cannot be greater than maximum size.';
    } else if (options.modifiedFrom !== null && options.modifiedTo !== null && options.modifiedFrom > options.modifiedTo) {
        tab.searchValidation = 'Modified from cannot be later than modified to.';
    } else {
        void runSearch(tab, query, options);
        return;
    }
    syncSearchControls(tab);
});
searchStop.addEventListener('click', () => {
    const tab = activeTab();
    if (!tab?.search) return;
    stopSearch(tab.search);
    if (!tab.entries.length) renderActiveTab();
    syncSearchControls(tab);
    showListingStatus(tab);
    searchQuery.focus();
});
function dismissSearch() {
    const tab = activeTab();
    if (!tab) return;
    closeSearch(tab);
    searchQuery.value = '';
    renderActiveTab();
    findButton.focus();
}
searchForm.querySelector('.tauri-search-close').addEventListener('click', dismissSearch);
searchForm.addEventListener('keydown', event => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    dismissSearch();
});
findButton.addEventListener('click', showSearch);
findMenu.addEventListener('click', event => {
    event.stopPropagation();
    findMenu.closest('.menu-item').classList.remove('open');
    showSearch();
});
findMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    findMenu.click();
});

const dashboardOverview = document.createElement('div');
dashboardOverview.className = 'tauri-dashboard-overview';
const dashboardWorkspace = document.createElement('div');
dashboardWorkspace.className = 'tauri-dashboard-shortcuts';
const dashboardDiskList = document.createElement('div');
dashboardDiskList.className = 'tauri-dashboard-disks';
const dashboardCharts = new Map();

for (const [title, content] of [['Disk Stats', dashboardDiskList], ['Workspace', dashboardWorkspace]]) {
    const section = document.createElement('section');
    section.setAttribute('aria-label', title);
    const heading = document.createElement('h2');
    heading.className = 'tauri-group-heading';
    heading.textContent = title;
    section.append(heading, content);
    dashboardOverview.append(section);
}

function showDashboardOverview(tab) {
    if (tab.path !== DASHBOARD_LOCATION) return;
    renderDashboardWorkspace();
    if (dashboardOverview.parentElement === main) return;
    reconcileDeviceSpaceProbes();
    main.prepend(dashboardOverview);
}

function renderDashboardWorkspace() {
    const tab = activeTab();
    if (tab?.path !== DASHBOARD_LOCATION || tab.status !== 'ready') return;
    const entries = new Map(tab.entries.map(entry => [entry.path, entry]));
    dashboardWorkspace.className = `tauri-dashboard-shortcuts ${viewMode === 'grid' ? 'grid_view grid3' : 'list_view'}`;
    for (const card of dashboardWorkspace.querySelectorAll('.tauri-workspace-card')) {
        const icon = card.querySelector('.tauri-icon-wrap');
        unobservePreview(icon);
        nativeIconObserver?.unobserve(icon);
        unobserveFolderSizeCard(card);
    }
    dashboardWorkspace.replaceChildren();
    for (const [index, item] of workspaceItems.entries()) {
        const entry = entries.get(item.path) || item;
        const card = makeEntryCard(entry, 'tauri-workspace-card', item.name);
        card.dataset.workspaceIndex = index;
        card.addEventListener('click', event => {
            if (entry.isDirectory && (event.ctrlKey || event.metaKey)) {
                if (!entry.isLossy && canActivateEntry(tab)) createTab(entry.path);
            } else {
                void activateEntry(tab, entry);
            }
        });
        dashboardWorkspace.append(card);
    }
    if (!workspaceItems.length) dashboardWorkspace.textContent = 'No workspace items';
}

function renderDashboardDisks() {
    const disks = dashboardDisks();
    for (const [path, chart] of dashboardCharts) {
        if (disks.has(path)) continue;
        chart.element.remove();
        dashboardCharts.delete(path);
    }
    for (const [path, name] of disks) {
        let chart = dashboardCharts.get(path);
        if (!chart) {
            const element = document.createElement('div');
            element.className = 'chart-container';
            const title = document.createElement('button');
            title.className = 'chart-title';
            title.type = 'button';
            title.title = path;
            title.addEventListener('click', event => {
                if (event.ctrlKey || event.metaKey) createTab(path);
                else navigate(path);
            });
            const ring = document.createElement('div');
            ring.className = 'tauri-dashboard-ring';
            ring.setAttribute('aria-hidden', 'true');
            const detail = document.createElement('div');
            detail.className = 'chart-meta';
            element.append(title, ring, detail);
            dashboardDiskList.append(element);
            chart = { element, title, ring, detail };
            dashboardCharts.set(path, chart);
        }
        chart.title.textContent = name;
        renderDashboardDisk(path);
    }
}

function renderDashboardDisk(path) {
    const chart = dashboardCharts.get(path);
    if (!chart) return;
    const probe = deviceSpaceProbes.get(path);
    const capacity = probe?.capacity;
    chart.ring.hidden = !capacity;
    if (!capacity) {
        chart.detail.textContent = probe?.summary || 'Checking disk space…';
        return;
    }
    const percent = probe.usedPercent;
    chart.ring.style.setProperty('--used', `${percent}%`);
    chart.ring.dataset.level = percent <= 70 ? 'normal' : percent <= 80 ? 'warning' : 'critical';
    chart.detail.textContent = `${formatSize(capacity.total - capacity.available)} Used · ${formatSize(capacity.available)} Free`;
}

function dashboardListing() {
    return invoke('list_dashboard', { workspacePaths: [...new Set(workspaceItems.map(item => item.path))] });
}

const recentLoads = new WeakMap();

function loadDeferredRecent(deferred, owners, path) {
    const load = {};
    for (const [tab] of owners) recentLoads.set(tab, load);
    if (!deferred?.length) return;

    const currentOwners = () => owners.filter(([tab, requestId]) =>
        recentLoads.get(tab) === load && ownsRequest(tab, path, requestId));
    const queue = deferred.values();
    async function worker() {
        while (currentOwners().length) {
            const next = queue.next();
            if (next.done) return;
            const { uri, path: entryPath } = next.value;
            const entry = await invoke('load_recent_entry', { uri }).catch(() => undefined);
            if (entry === undefined) continue;
            for (const [tab] of currentOwners()) {
                patchTransferEntries(tab, entry ? new Set() : new Set([entryPath]), entry ? [entry] : [], [], {
                    preserveStatus: message.textContent !== listingMessage(tab)
                });
            }
        }
    }
    for (let index = 0; index < Math.min(4, deferred.length); index++) void worker();
}

let dashboardRevision = 0;
async function updateDashboards() {
    const owners = tabs.filter(tab => tab.path === DASHBOARD_LOCATION && tab.status === 'ready')
        .map(tab => [tab, tab.requestId]);
    const revision = ++dashboardRevision;
    if (!owners.length) return;
    try {
        const listing = await dashboardListing();
        if (revision !== dashboardRevision) return;
        const current = owners.filter(([tab, requestId]) => ownsRequest(tab, DASHBOARD_LOCATION, requestId));
        const pendingPaths = new Set(listing.deferred?.map(entry => entry.path));
        for (const [tab] of current) {
            const retained = tab.entries.filter(entry => pendingPaths.has(entry.path));
            applyWatchedListing(tab, { ...listing, entries: [...listing.entries, ...retained] }, []);
        }
        loadDeferredRecent(listing.deferred, current, DASHBOARD_LOCATION);
    } catch (error) {
        if (revision === dashboardRevision && activeTab()?.path === DASHBOARD_LOCATION) {
            showMessage(`Could not update Dashboard: ${error?.message || String(error)}`, 'error');
        }
    }
}

function openRecent(inNewTab = false) {
    if (!recentSupported) return;
    if (inNewTab) createTab(RECENT_LOCATION);
    else navigate(RECENT_LOCATION);
}

function navigate(path) {
    const tab = activeTab();
    if (path && tab) {
        hideLocationInput();
        rememberView();
        loadDirectory(tab, path, { preserveOnError: true, resetFilter: true });
    }
}

async function refreshDirectory() {
    const tab = activeTab();
    if (!tab?.path || tab.path === PROPERTIES_LOCATION) return;
    const path = tab.path;
    const requestId = tab.requestId + 1;
    const hadFileFocus = main.contains(document.activeElement) && document.activeElement.matches('.tauri-entry');
    rememberView();
    if (hadFileFocus) main.focus({ preventScroll: true });
    // The directory reload rebuilds its cards. Only sidebar icons need reobserving.
    refreshNativeIcons(sidebar);
    await loadDirectory(tab, path, { addHistory: false, resetFilter: true });
    if (hadFileFocus && activeTab() === tab && ownsRequest(tab, path, requestId) && document.activeElement === main) {
        const card = [...main.querySelectorAll('.tauri-entry')].find(item => item.dataset.path === tab.focusedPath);
        card?.focus({ preventScroll: true });
    }
}

function newTab(path, saved = null) {
    return {
        id: nextTabId++, path,
        history: saved ? [...saved.history] : [],
        historyIndex: saved?.historyIndex ?? -1,
        saved: saved ? { path, history: [...saved.history], historyIndex: saved.historyIndex } : null,
        scrollTop: saved?.scrollTop || 0,
        requestId: 0, busy: false, status: 'loading', error: '', restoreNotice: '',
        filter: '', selected: new Set(), selectionAnchor: null, focusedPath: null,
        entries: [], visiblePaths: [], failures: []
    };
}

async function openNewWindow(path) {
    try {
        await invoke('open_new_window', { path });
    } catch (error) {
        showMessage(`Could not open a new window: ${error?.message || String(error)}`, 'error');
    }
}

function createTab(path) {
    if (path === PROPERTIES_LOCATION) path = homePath;
    const existing = isUtilityLocation(path) && tabs.find(tab => tab.path === path);
    if (existing) {
        activateTab(existing.id);
        return;
    }
    if (tabs.length >= MAX_TABS) { showMessage(`At most ${MAX_TABS} tabs can be open.`, 'notice'); return; }
    rememberView();
    const tab = newTab(path);
    tabs.push(tab);
    activeTabId = tab.id;
    renderActiveTab();
    void loadDirectory(tab, path);
}

function activateTab(id) {
    if (id === activeTabId) return;
    if (!tabs.some(tab => tab.id === id)) return;
    rememberView();
    activeTabId = id;
    const tab = activeTab();
    if (tab.search && tab.search.showHidden !== showHidden) void runSearch(tab, tab.search.query, tab.search.options);
    else renderActiveTab();
    focusActiveTab();
    saveSession();
}

function cycleTabs(step) {
    if (tabs.length < 2) return;
    const index = tabs.findIndex(tab => tab.id === activeTabId);
    activateTab(tabs[(index + step + tabs.length) % tabs.length].id);
}

function closeTab(id) {
    const index = tabs.findIndex(tab => tab.id === id);
    if (index < 0) return;
    rememberView();
    closeSearch(tabs[index]);
    if (tabs.length === 1) {
        tabs[0].requestId++;
        const home = newTab(homePath);
        tabs[0] = home;
        activeTabId = home.id;
        void loadDirectory(home, homePath);
        main.focus({ preventScroll: true });
        return;
    }
    const [closed] = tabs.splice(index, 1);
    closed.requestId++;
    if (activeTabId === id) activeTabId = tabs[Math.max(0, index - 1)].id;
    renderActiveTab();
    focusActiveTab();
    saveSession();
}

function navigateHistory(delta) {
    const tab = activeTab();
    if (!tab) return;
    const nextIndex = tab.historyIndex + delta;
    if (nextIndex < 0 || nextIndex >= tab.history.length) return;
    rememberView();
    loadDirectory(tab, tab.history[nextIndex], { addHistory: false, historyIndex: nextIndex, preserveOnError: true });
}

async function navigateUp() {
    const tab = activeTab();
    if (!canNavigateUp(tab)) return;
    const requestId = tab.requestId;
    try {
        const parent = await invoke('parent_directory', { path: tab.path });
        if (parent && activeTab() === tab && tab.requestId === requestId) navigate(parent);
    } catch (error) {
        if (activeTab() === tab && tab.requestId === requestId) {
            showMessage(error?.message || String(error), 'error');
        }
    }
}

function canNavigateUp(tab) {
    if (!validBrowsePath(tab?.path) || tab.status === 'loading') return false;
    if (providerURL(tab.path)) return breadcrumbPaths(tab.path).length > 1;
    if (tab.path.startsWith('/')) return /[^/]/.test(tab.path);
    const path = tab.path.replace(/[\\/]+$/, '');
    return !/^[a-z]:$/i.test(path) && !/^\\\\[^\\/]+[\\/][^\\/]+$/.test(path);
}

function renameCard(path) {
    return main.querySelector(`.tauri-entry[data-path="${CSS.escape(path)}"]`);
}

function mountRenameEditor(session, edit) {
    const form = renameTemplate.content.firstElementChild.cloneNode(true);
    const input = form.querySelector('input');
    const error = form.querySelector('.tauri-rename-error');
    error.id = `tauri-rename-error-${++renameEditorId}`;
    input.setAttribute('aria-describedby', error.id);
    if (session.multiple) input.setAttribute('aria-label', `Name for ${edit.entry.name}`);
    input.value = edit.value;
    input.readOnly = edit.pending;
    edit.editor = { form, input, error };
    form.addEventListener('submit', event => {
        event.preventDefault();
        void submitRename(session, edit);
    });
    input.addEventListener('input', () => {
        edit.value = input.value;
        showRenameError(edit, '');
    });
    input.addEventListener('focus', () => {
        session.focused = edit;
        const extension = edit.entry.isDirectory ? -1 : edit.value.lastIndexOf('.');
        input.setSelectionRange(0, extension > 0 ? extension : edit.value.length);
    });
    input.addEventListener('keydown', event => {
        if (event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            closeInlineRename();
        } else if (event.key === 'Tab' && session.edits.size > 1 && !event.ctrlKey && !event.metaKey) {
            event.preventDefault();
            const edits = [...session.edits.values()];
            const next = (edits.indexOf(edit) + (event.shiftKey ? -1 : 1) + edits.length) % edits.length;
            focusRenameEdit(edits[next]);
        }
    });
    showRenameError(edit, edit.error);
    document.body.append(form);
    session.mounted.add(edit);
}

function removeRenameEditor(session, edit) {
    edit.editor?.form.remove();
    edit.editor = null;
    session.mounted.delete(edit);
}

function positionRenameEditor() {
    const session = renameSession;
    if (!session) return;
    if (activeTab() !== session.tab || !ownsRequest(session.tab, session.path, session.requestId)) {
        closeInlineRename(false);
        return;
    }
    const bounds = main.getBoundingClientRect();
    const topEdge = Math.max(bounds.top, main.querySelector('.tauri-list-header')?.getBoundingClientRect().bottom ?? 0);
    const visible = new Set();
    for (const card of main.querySelectorAll('.tauri-entry')) {
        const edit = session.edits.get(card.dataset.path);
        if (!edit) continue;
        const name = card.querySelector('.tauri-entry-name');
        const label = name?.getBoundingClientRect();
        if (!label || label.top < topEdge || label.bottom > bounds.bottom || label.width <= 0 || label.height <= 0) continue;
        visible.add(edit);
        if (!edit.editor) mountRenameEditor(session, edit);
        const { form } = edit.editor;
        const cardBounds = card.getBoundingClientRect();
        const detailsTop = viewMode === 'grid' ? name.nextElementSibling?.getBoundingClientRect().top : undefined;
        const editorTop = Math.max(topEdge, cardBounds.top);
        const editorBottom = Math.min(bounds.bottom, cardBounds.bottom, detailsTop ?? cardBounds.bottom);
        const height = Math.min(editorBottom - editorTop, Math.max(28, label.height + 6));
        const top = Math.max(editorTop, Math.min(editorBottom - height, label.top + (label.height - height) / 2));
        form.style.left = `${label.left}px`;
        form.style.top = `${top}px`;
        form.style.width = `${label.width}px`;
        form.style.height = `${height}px`;
        form.style.fontSize = getComputedStyle(name).fontSize;
        form.toggleAttribute('data-error-above', bounds.bottom - top - height < 60);
    }
    for (const edit of session.mounted) {
        if (!visible.has(edit)) removeRenameEditor(session, edit);
    }
}

function focusRenameEdit(edit) {
    const session = renameSession;
    if (!session || !edit) return;
    if (!renameCard(edit.entry.path) && virtualView) {
        const view = virtualView;
        const index = session.tab.visiblePaths.indexOf(edit.entry.path);
        const section = view.sections.find(section => index >= section.start && index < section.end);
        if (section) {
            const top = Math.floor((index - section.start) / view.columns) * view.stride;
            main.scrollTo({ top: main.scrollTop + top - virtualViewport(view, section).top, behavior: 'instant' });
            renderVirtualRows();
        }
    }
    renameCard(edit.entry.path)?.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    positionRenameEditor();
    edit.editor?.input.focus({ preventScroll: true });
}

function closeInlineRename(restoreFocus = true) {
    const session = renameSession;
    if (!session) return;
    renameSession = null;
    for (const edit of session.mounted) removeRenameEditor(session, edit);
    if (restoreFocus) renameCard(session.focused?.entry.path)?.focus({ preventScroll: true });
    if (pendingCopyConflicts.length) queueMicrotask(showNextCopyConflicts);
}

function showRenameError(edit, message) {
    edit.error = message;
    if (!edit.editor) return;
    const { input, error } = edit.editor;
    error.textContent = message;
    if (message) input.setAttribute('aria-invalid', 'true');
    else input.removeAttribute('aria-invalid');
}

function openInlineRename(tab, entries) {
    if (!tab || tab.busy || tab.status !== 'ready' || !entries.length || renameSession) return;
    const edits = new Map(entries.map(entry => [entry.path, {
        entry, value: entry.name, error: '', pending: false, editor: null
    }]));
    renameSession = {
        tab, path: tab.path, requestId: tab.requestId, edits, mounted: new Set(),
        focused: null, pending: false, multiple: edits.size > 1
    };
    focusRenameEdit(edits.values().next().value);
}

function renameSelected() {
    const tab = activeTab();
    if (!tab || renameButton.disabled) return;
    const entries = new Map(selectedSafeEntries(tab).map(entry => [entry.path, entry]));
    openInlineRename(tab, tab.visiblePaths.filter(path => entries.has(path)).map(path => entries.get(path)));
}

function createFolder() {
    return createEntry('create_folder', 'Folder');
}

async function createEntry(command, label, args = {}) {
    const tab = activeTab();
    if (!tab || newFolderButton.disabled) return;
    const path = tab.path;
    const requestId = tab.requestId;
    let created;
    tab.busy = true;
    updateActionButtons();
    try {
        created = await runFilesystemWrite(command, { parent: path, ...args }, `Create ${label.toLowerCase()}`,
            () => activeTab() === tab && ownsRequest(tab, path, requestId));
        for (const current of tabs) {
            if (current.status !== 'ready' || current.path !== path) continue;
            patchTransferEntries(current, new Set(), created.entry ? [created.entry] : [],
                created.entry ? [] : [created.path]);
        }
    } catch (error) {
        if (activeTab() === tab && ownsRequest(tab, path, requestId)) {
            showMessage(error?.message || String(error), 'error');
        }
        return;
    } finally {
        tab.busy = false;
        if (activeTab() === tab) updateActionButtons();
    }
    if (activeTab() !== tab || !ownsRequest(tab, path, requestId)) return;
    const createdPath = created.path;
    const entry = tab.entries.find(item => item.path === createdPath);
    if (!entry || !tab.visiblePaths.includes(createdPath)) {
        showMessage(entry ? `${label} created. Clear the filter to see it.` : `${label} created. Could not read its metadata.`, entry ? 'notice' : 'error');
        return;
    }
    tab.selected.clear();
    tab.selected.add(createdPath);
    tab.selectionAnchor = createdPath;
    updateSelection(tab);
    showMessage(`${label} created.`, 'success');
    openInlineRename(tab, [entry]);
}

async function submitRename(session, edit) {
    if (renameSession !== session || session.pending || !ownsRequest(session.tab, session.path, session.requestId)) return;
    const { entry, value: newName } = edit;
    const edits = [...session.edits.values()];
    const following = edits[edits.indexOf(edit) + 1] || edits.find(item => item !== edit);
    const finishEdit = () => {
        session.edits.delete(entry.path);
        removeRenameEditor(session, edit);
        if (!session.edits.size) closeInlineRename(false);
    };
    if (newName === entry.name) {
        finishEdit();
        if (following) focusRenameEdit(following);
        else renameCard(entry.path)?.focus({ preventScroll: true });
        return;
    }
    if (!newName || newName === '.' || newName === '..' || /[\0/]/.test(newName)
        || (windowsNetwork() && newName.includes('\\'))) {
        showRenameError(edit, 'Enter a single file or folder name.');
        return;
    }
    const parent = isAggregateLocation(session.path) ? entryParent(entry) : session.path;
    if (!parent) return;
    const source = devicePathKey(entry.path);
    const destinationPath = source.slice(0, source.lastIndexOf('/') + 1) + newName;
    const operation = { paths: operationPaths([entry, { path: destinationPath }], 'rename') };
    if (operationConflicts(operation.paths)) {
        showRenameError(edit, 'A file operation already uses an overlapping path.');
        return;
    }
    activeOperations.add(operation);
    const tab = session.tab;
    const scrollTop = activeTab() === tab ? main.scrollTop : 0;
    session.pending = true;
    tab.busy = true;
    edit.pending = true;
    if (edit.editor) edit.editor.input.readOnly = true;
    showRenameError(edit, '');
    updateActionButtons();
    try {
        const result = await runFilesystemWrite('rename_entry', {
            parent, sourceName: entry.name, newName
        }, 'Rename', () => activeTab() === tab && ownsRequest(tab, session.path, session.requestId));
        const restoreFocus = renameSession === session && edit.editor?.input === document.activeElement
            && ownsRequest(tab, session.path, session.requestId);
        if (renameSession === session) finishEdit();
        const focusNext = destination => {
            if (!restoreFocus) return;
            if (following && renameSession === session) focusRenameEdit(following);
            else renameCard(destination)?.focus({ preventScroll: true });
        };
        const destination = typeof result === 'string' ? result : result.path;
        const remap = current => {
            if (current.selected.delete(entry.path)) current.selected.add(destination);
            if (current.selectionAnchor === entry.path) current.selectionAnchor = destination;
            if (current.focusedPath === entry.path) current.focusedPath = destination;
        };
        if (typeof result !== 'string') {
            for (const current of tabs) {
                if (current.status !== 'ready' || (current.path !== parent
                    && !(isAggregateLocation(current.path) && current.entries.some(item => item.path === entry.path)))) continue;
                remap(current);
                patchTransferEntries(current, new Set([entry.path]), result.entry ? [result.entry] : [],
                    result.entry ? [] : [destination]);
            }
            if (activeTab() === tab && ownsRequest(tab, session.path, session.requestId)) {
                focusNext(destination);
                showMessage('Renamed item.', 'success');
            }
            return;
        }
        if (!ownsRequest(tab, session.path, session.requestId)) return;
        remap(tab);
        await loadDirectory(tab, session.path, { addHistory: false });
        if (activeTab() === tab && ownsRequest(tab, session.path, session.requestId + 1) && tab.status === 'ready') {
            main.scrollTop = scrollTop;
            focusNext(destination);
            showMessage('Renamed item.', 'success');
        }
    } catch (error) {
        if (renameSession === session) {
            showRenameError(edit, error?.message || String(error));
        } else if (activeTab() === tab && ownsRequest(tab, session.path, session.requestId)) {
            showMessage(error?.message || String(error), 'error');
        }
    } finally {
        releaseOperation(operation);
        session.pending = false;
        tab.busy = false;
        edit.pending = false;
        if (edit.editor) edit.editor.input.readOnly = false;
        if (activeTab() === tab) updateActionButtons();
    }
}

const undoTrash = document.querySelector('[data-action="undo-trash"]');
const trashButton = document.querySelector('.tauri-trash');
const trashName = navigator.platform.startsWith('Win') ? 'Recycle Bin' : 'Trash';
if (trashName === 'Recycle Bin') {
    trashMenu.firstChild.textContent = 'Move to Recycle Bin';
    trashButton.title = 'Move to Recycle Bin';
    trashButton.setAttribute('aria-label', trashButton.title);
    undoTrash.firstChild.textContent = 'Undo Move to Recycle Bin';
}
let trashBusy = false;

function moveToTrash() {
    if (trashButton.disabled || deleteDialog.open) return;
    const entries = selectedSafeEntries(activeTab());
    if (entries?.length) void runTrash(false, entries.map(entry => entry.path));
}

async function runTrash(undo, paths = []) {
    if (trashBusy || (undo && undoTrash.hidden)) return;
    trashBusy = true;
    updateActionButtons();
    showMessage(undo ? `Restoring from ${trashName}…` : `Moving to ${trashName}…`);
    try {
        const { completed, errors, canUndo } = await invoke('trash_action', { paths, undo });
        undoTrash.hidden = !canUndo;
        const removed = new Set(undo ? [] : completed);
        const parentKey = path => devicePathKey(pathParent(path) || '');
        const parents = new Set(completed.map(parentKey));
        const restored = [];
        if (undo) {
            const open = new Set(tabs.map(tab => devicePathKey(tab.path)));
            const visible = completed.filter(path => open.has(parentKey(path)));
            for (let i = 0; i < visible.length; i += 16) {
                restored.push(...await Promise.all(visible.slice(i, i + 16).map(path =>
                    invoke('entry_properties', { path }).catch(() => null))));
            }
        }
        for (const tab of tabs) {
            if (tab.status !== 'ready') continue;
            const additions = restored.filter(entry => entry && parentKey(entry.path) === devicePathKey(tab.path));
            patchTransferEntries(tab, removedListingPaths(tab, removed), additions, [], { movedParents: parents });
        }
        invalidateRemovedLocations(removed);
        if (errors.length) {
            const summary = completed.length ? `${undo ? 'Restored' : 'Trashed'} ${itemCount(completed.length)}. ` : '';
            showMessage(summary + errors[0], 'error');
        } else {
            showMessage(undo ? `Restored ${itemCount(completed.length)}.`
                : `Moved ${itemCount(completed.length)} to ${trashName}. Ctrl+Z to undo.`, 'success');
        }
    } catch (error) {
        showMessage(`${undo ? 'Undo' : `Move to ${trashName}`} failed: ${error?.message || String(error)}`, 'error');
    } finally {
        trashBusy = false;
        updateActionButtons();
    }
}

function requestDelete() {
    const tab = activeTab();
    const entries = tab && selectedSafeEntries(tab);
    if (deleteMenu.classList.contains('disabled') || !entries?.length || deleteDialog.open) return;
    deleteConfirmation = { tab, path: tab.path, requestId: tab.requestId, entries: [...entries], returnFocus: document.activeElement };
    const target = entries.length === 1 ? `"${entries[0].name}"` : `${entries.length} selected items`;
    deleteDescription.textContent = `Permanently delete ${target}? This cannot be undone.`;
    deleteDialog.showModal();
    document.querySelector('.tauri-delete-cancel').focus();
}

function setDeleteProgress(session, event) {
    if (session.finished) return;
    watchFilesystemProgress(session);
    const { bar: progressBar, status: progressStatus } = session.progress;
    if (event.phase === 'scanning' && !session.cancelRequested) {
        progressStatus.textContent = `Scanning: ${event.count} items`;
        progressBar.removeAttribute('value');
    } else if (event.phase === 'deleting' && !session.cancelRequested) {
        progressStatus.textContent = `Deleting: ${event.removed} of ${event.total}`;
        progressBar.max = Math.max(1, event.total);
        progressBar.value = event.removed;
    }
}

function finishDelete(session, event) {
    if (session.finished) return;
    unmountOperationProgress(session);
    const result = event.result;
    updateActionButtons();
    if (activeTab() !== session.tab || !ownsRequest(session.tab, session.path, session.requestId)) return;
    if ((result?.cancelled || result?.failures.length) &&
        (document.activeElement === document.body || document.activeElement === session.returnFocus)) {
        const remaining = main.querySelector('.tauri-entry[aria-pressed="true"]');
        remaining?.focus({ preventScroll: true });
    }
    if (event.phase === 'failed') {
        showMessage(event.cancelled ? 'Delete cancelled.' : `Delete failed: ${event.message}`, event.cancelled ? 'notice' : 'error');
    } else if (result.cancelled) {
        showMessage(`Delete cancelled after removing ${itemCount(result.removed)}.`, 'notice');
    } else if (result.failures.length) {
        showMessage(`Delete incomplete after removing ${itemCount(result.removed)}. ${result.failures[0].name}: ${result.failures[0].message}`, 'error');
    } else {
        showMessage(`Deleted ${itemCount(result.completed.length)}.`, 'success');
    }
}

async function submitDelete(event) {
    event.preventDefault();
    const confirmation = deleteConfirmation;
    if (!confirmation || !ownsRequest(confirmation.tab, confirmation.path, confirmation.requestId)) {
        deleteDialog.close();
        return;
    }
    const paths = operationPaths(confirmation.entries, 'delete');
    deleteDialog.close();
    if (operationConflicts(paths)) {
        showMessage('A file operation already uses an overlapping path.', 'notice');
        return;
    }
    const session = {
        ...confirmation, paths, mode: 'delete', id: null, cancelRequested: false, finished: false
    };
    const groups = new Map();
    for (const entry of session.entries) {
        const parent = isAggregateLocation(session.path) ? entryParent(entry) : session.path;
        if (!parent) return;
        if (!groups.has(parent)) groups.set(parent, []);
        groups.get(parent).push(entry);
    }
    mountOperationProgress(session, `Delete from ${session.path}`, 'Scanning...', false);
    const result = { completed: [], failures: [], cancelled: false, removed: 0 };
    const removedRoots = new Set();
    const orderedGroups = [...groups].sort(([a], [b]) => a.length - b.length);
    for (const [parent, entries] of orderedGroups) {
        if (pathWasRemoved(parent, removedRoots)) continue;
        if (session.cancelRequested) {
            result.cancelled = true;
            break;
        }
        session.id = null;
        let done = false;
        let complete;
        const completion = new Promise(resolve => { complete = resolve; });
        try {
            const progress = window.sfmBridge.channel(value => {
                if (value.phase === 'finished' || value.phase === 'failed') {
                    done = true;
                    complete(value);
                } else {
                    setDeleteProgress(session, value);
                }
            });
            session.id = await invoke('start_delete', { parent, names: entries.map(entry => entry.name), progress });
            if (!done && session.cancelRequested) {
                session.cancelRequested = false;
                void cancelOperation(session);
            }
            const outcome = await completion;
            if (outcome.phase === 'failed') {
                if (groups.size === 1) {
                    finishDelete(session, outcome);
                    return;
                }
                if (outcome.cancelled) result.cancelled = true;
                else result.failures.push({ name: entries[0].name, message: outcome.message });
            } else {
                const completed = new Set(outcome.result.completed);
                const removed = new Set(entries.filter(entry => completed.has(entry.name)).map(entry => entry.path));
                for (const tab of tabs) {
                    if (tab.status === 'ready') patchTransferEntries(tab, removedListingPaths(tab, removed));
                }
                invalidateRemovedLocations(removed);
                for (const path of removed) removedRoots.add(devicePathKey(path));
                result.completed.push(...removed);
                result.failures.push(...outcome.result.failures);
                result.removed += outcome.result.removed;
                result.cancelled = outcome.result.cancelled;
            }
        } catch (error) {
            if (groups.size === 1) {
                finishDelete(session, { phase: 'failed', message: error?.message || String(error), cancelled: false });
                return;
            }
            result.failures.push({ name: entries[0].name, message: error?.message || String(error) });
        }
        if (result.cancelled || session.cancelRequested) {
            result.cancelled = true;
            break;
        }
    }
    finishDelete(session, { phase: 'finished', result });
}

let draggingOutsideApp = false;

async function start() {
    if (navigator.platform.startsWith('Win')) document.documentElement.style.setProperty('--window-radius', '0px');
    try {
        if (nativeConfig) {
            void watchSystemTheme().catch(() => {});
            window.sfmBridge.onIconThemeChanged(() => refreshNativeIcons())
                .then(unlisten => { stopWatchingIconTheme = unlisten; }).catch(() => {});
        }
        homePath = await invoke('home_directory');
        filesystemPath = await invoke('filesystem_root', { path: homePath });
        await loadThemeManifest();
        const isWindowsPath = path => /^(?:[A-Z]:[\\/]|\\\\)/i.test(path);
        const pollWindows = isWindowsPath(filesystemPath);
        const configError = await initializeConfig().then(() => null, error => error);
        if (configError) console.warn('Could not load settings', configError);
        const recovery = nativeConfig && !secondaryWindow && !pollWindows
            ? await invoke('recover_interrupted_deletes').catch(error => [`Could not check interrupted file operations: ${error?.message || String(error)}`])
            : [];
        window.sfmBridge.onDevicesChanged(scheduleDeviceRefresh)
            .then(unlisten => { stopWatchingDevices = unlisten; })
            .catch(() => {});
        watchExternalFileDrops({
            listen: window.sfmBridge.onExternalFileDrag,
            getPayload(entries) {
                const tab = activeTab();
                return !draggingOutsideApp && tab?.status === 'ready' && !tab.search && !tab.busy && !document.querySelector('dialog[open]')
                    ? { tab, path: tab.path, requestId: tab.requestId, entries, external: true } : null;
            },
            resolveTarget: fileDropTarget,
            drop: submitFileDrop
        }).then(unlisten => { stopWatchingFileDrops = unlisten; }).catch(() => {});
        directoryWatch = watchOpenDirectories({
            listen: window.sfmBridge.onDirectoryChanged,
            watch: paths => invoke('watch_directories', { paths, beforeRead: nativeConfig && pollWindows }),
            registerBeforeRead: nativeConfig && pollWindows,
            list: path => invoke('list_directory', { path }),
            tabs: path => tabs.filter(tab => (tab.status === 'ready' || tab.status === 'loading')
                && validBrowsePath(tab.path) && (path === undefined || path === tab.path)),
            apply: applyWatchedListing,
            reportError(tab, error) {
                    if (activeTab() === tab && (error?.code === 'timedOut' || message.textContent === listingMessage(tab))) {
                    showMessage(`Could not update folder: ${error?.message || String(error)}`, 'error');
                }
            }
        });
        const initialDevices = refreshDevices();
        if (pollWindows) devicePollTimer = setInterval(scheduleDeviceRefresh, 10000);
        renderSidebar();
        restoreSession();
        document.body.classList.remove('tauri-starting');
        if (!secondaryWindow) void initialDevices.then(reconnectSavedProfiles);
        if (Array.isArray(recovery) && recovery.length) {
            const list = document.getElementById('operation-recovery-messages');
            for (const message of recovery) {
                const item = document.createElement('li');
                item.textContent = message;
                list.append(item);
            }
            showHelpDialog('operation-recovery-dialog', document.activeElement);
        }
        invoke('recent_supported').then(supported => {
            recentSupported = supported === true;
            renderSidebar();
            const action = document.querySelector('[data-action="go-recent"]');
            action.classList.toggle('disabled', !recentSupported);
            action.setAttribute('aria-disabled', String(!recentSupported));
        }).catch(() => {});
        if (configError) showMessage(`Could not load settings: ${configError?.message || String(configError)}`, 'error');
        invoke('delete_supported').then(supported => {
            deleteSupported = supported === true;
            updateActionButtons();
        }).catch(error => {
            deleteMenu.title = `Delete unavailable: ${error?.message || String(error)}`;
        });
        invoke('zip_compression_supported').then(supported => {
            zipCompressionSupported = supported === true;
            updateActionButtons();
        }).catch(() => {});
        invoke('copy_supported').then(supported => {
            copySupported = supported === true;
            updateActionButtons();
        }).catch(error => {
            copyButton.title = `Copy unavailable: ${error?.message || String(error)}`;
            pasteButton.title = copyButton.title;
        });
        try {
            const places = await invoke('user_places');
            userPlaces = Array.isArray(places) ? places : [];
            renderSidebar();
        } catch (error) {
            sidebar.title = `Could not load user folders: ${error?.message || String(error)}`;
        }
    } catch (error) {
        document.body.classList.remove('tauri-starting');
        renderState('Could not start the file browser', error?.message || String(error));
        showMessage(error?.message || String(error), 'error');
    }
}

backButton.addEventListener('click', () => navigateHistory(-1));
forwardButton.addEventListener('click', () => navigateHistory(1));
upButton.addEventListener('click', navigateUp);

function handleContextMenu(event) {
    const keyboard = event.type === 'keydown';
    if (keyboard && !(event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10'))) return;
    const fromSidebar = event.currentTarget === sidebar;
    const card = fromSidebar ? event.target.closest('.tauri-place')
        : event.target.closest('.tauri-entry, .tauri-workspace-card[data-workspace-index]') || ((!keyboard || event.target === main) ? main : null);
    if (!card || (fromSidebar && !card.dataset.path && !sidebarPlaceActions.has(card))) return;
    event.preventDefault();
    event.stopPropagation();
    const bounds = card.getBoundingClientRect();
    openFileMenu(card, event.clientX || bounds.left, event.clientY || bounds.bottom,
        fromSidebar ? card.dataset.path : null);
}
for (const area of [main, sidebar]) {
    area.addEventListener('contextmenu', handleContextMenu);
    area.addEventListener('keydown', handleContextMenu);
}
function closeSidebarMenu() {
    if (fileMenuContext && sidebar.contains(fileMenuContext.card)) closeFileMenu();
}
fileMenu.addEventListener('mouseleave', closeSidebarMenu);
window.addEventListener('blur', closeSidebarMenu);
fileMenu.addEventListener('keydown', event => {
    event.stopPropagation();
    const flyout = event.target.closest('.tauri-menu-flyout');
    if (event.key === 'Tab') {
        closeFileMenu();
        return;
    }
    if (flyout && ['ArrowLeft', 'Escape'].includes(event.key)) {
        event.preventDefault();
        closeFileMenuFlyout(true);
        return;
    }
    if (event.key === 'Escape') {
        event.preventDefault();
        closeFileMenu();
        return;
    }
    if (event.key === 'ArrowRight' && event.target.getAttribute('aria-haspopup') === 'menu') {
        event.preventDefault();
        event.target.click();
        return;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const enabled = [...(flyout || fileMenu).children].filter(item => item.matches('button:enabled'));
    const index = enabled.indexOf(document.activeElement);
    const step = event.key === 'ArrowUp' ? -1 : 1;
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? enabled.length - 1
        : (index + step + enabled.length) % enabled.length;
    if (!flyout) closeFileMenuFlyout();
    enabled[next]?.focus();
});
document.addEventListener('pointerdown', event => {
    if (!fileMenu.contains(event.target)) closeFileMenu(false);
    if (renameSession && !event.target.closest('.tauri-inline-rename')) closeInlineRename(false);
});
installDragSelection({
    viewport: main,
    rectangle: document.querySelector('.selection-rectangle'),
    activeTab,
    virtualView: () => virtualView,
    updateSelection,
    clearSelection
});
function startFileDrag(card) {
    const tab = activeTab();
    if (tab?.status !== 'ready' || tab.search || tab.busy || !card.isConnected
        || document.querySelector('dialog[open]')) return null;
    const entry = tab.entries.find(item => item.path === card.dataset.path);
    if (!entry || entry.isLossy) return null;
    if (!tab.selected.has(entry.path)) selectEntry(tab, entry, {});
    const entries = selectedSafeEntries(tab);
    if (!entries?.length) return null;
    closeFileMenu(false);
    return { tab, path: tab.path, requestId: tab.requestId, entries };
}

function fileDropTarget(node, payload, mode) {
    const { tab, path, requestId, entries } = payload;
    if (!node || activeTab() !== tab || !ownsRequest(tab, path, requestId) || isOnUnavailableDevice(path)) return null;
    const workspace = node.closest('.tauri-workspace-shortcuts');
    if (workspace) return { element: workspace, action: 'workspace' };
    if (!copySupported || (mode === 'move' && !deleteSupported)) return null;
    const element = node.closest('.tauri-entry, .tauri-tab, .tauri-place[data-path]');
    let destination;
    if (element?.matches('.tauri-entry')) {
        const entry = tab.entries.find(item => item.path === element.dataset.path);
        if (entry?.isDirectory && !entry.isLossy && entry.isWritable !== false) destination = entry.path;
    } else if (element?.matches('.tauri-tab')) {
        const target = tabs.find(item => String(item.id) === element.dataset.tabId);
        if (target?.status === 'ready' && !target.search && validSessionPath(target.path)) destination = target.path;
    } else if (element?.matches('.tauri-place')) {
        destination = element.dataset.path;
    } else if (mode === 'copy' && (node.matches('.main, .tauri-directory, .tauri-group, .tauri-group-items, .tauri-virtual-rows')
        || (node.closest('.tauri-state') && !node.closest('button')))) {
        destination = path;
    }
    if (!validSessionPath(destination) || isOnUnavailableDevice(destination)) return null;
    const key = devicePathKey(destination);
    if (mode === 'move' && key === devicePathKey(path)) return null;
    if (entries.some(entry => {
        const source = devicePathKey(entry.path);
        return key === source || (entry.isDirectory && key.startsWith(`${source}/`));
    })) return null;
    return { element: element || main, path: destination };
}

async function addExternalDropToWorkspace({ tab, path, requestId, entries }) {
    if (entries.length > 256) {
        showMessage('Drop up to 256 items at a time to add Workspace shortcuts.', 'notice');
        return;
    }
    const items = [];
    let skipped = 0;
    const ownsDrop = () => activeTab() === tab && ownsRequest(tab, path, requestId);
    for (const entry of entries) {
        if (!ownsDrop()) return;
        try {
            const item = await invoke('entry_properties', { path: entry.path });
            if (item?.path !== entry.path || item.isLossy || !item.name) skipped++;
            else items.push(item);
        } catch {
            skipped++;
        }
    }
    if (!ownsDrop()) return;
    addToWorkspace(tab, items, false);
    if (skipped) showMessage(`Could not add ${skipped} dropped item${skipped === 1 ? '' : 's'} to Workspace.`, 'error');
}

function submitFileDrop(payload, destination, mode, target) {
    if (target?.action === 'workspace') {
        if (payload.external) void addExternalDropToWorkspace(payload);
        else addToWorkspace(payload.tab, payload.entries);
        return;
    }
    if (waitingTransfers.size >= MAX_WAITING_TRANSFERS) {
        showMessage('Too many transfers are waiting.', 'notice');
        return;
    }
    beginCopy(payload.tab, payload.entries, { destination, mode, clipboard: null });
}

installFileDragDrop({
    viewport: main,
    startDrag: startFileDrag,
    resolveTarget: fileDropTarget,
    drop: submitFileDrop,
    async dragOutside(entries) {
        if (draggingOutsideApp) return;
        draggingOutsideApp = true;
        try {
            await invoke('drag_files_out', { paths: entries.map(entry => entry.path) });
        } catch (error) {
            showMessage(`Could not start file drag: ${error?.message || String(error)}`, 'error');
        } finally {
            draggingOutsideApp = false;
        }
    }
});
main.addEventListener('scroll', () => closeFileMenu());
window.addEventListener('resize', () => closeFileMenu());

document.addEventListener('keydown', async event => {
    const switchTab = event.ctrlKey && !event.altKey && event.key === 'Tab';
    const closeActive = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'w';
    if (switchTab || closeActive) {
        event.preventDefault();
        if (document.querySelector('dialog[open]')) return;
        if (switchTab) cycleTabs(event.shiftKey ? -1 : 1);
        else if (!event.repeat) closeTab(activeTabId);
        return;
    }
    if (document.querySelector('dialog[open]')) return;
    if (renameSession && event.key === 'Escape') {
        event.preventDefault();
        closeInlineRename();
        return;
    }
    const editable = event.target.isContentEditable || ['INPUT', 'TEXTAREA'].includes(event.target.tagName);
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        showSearch();
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'l') {
        event.preventDefault();
        showLocationInput();
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 't') {
        event.preventDefault();
        createTab(activeTab()?.path || homePath);
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'b') {
        event.preventDefault();
        setSidebarExpanded(!sidebarExpanded, true);
    } else if (!editable && (event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === 'n') {
        event.preventDefault();
        createFolder();
    } else if (!editable && event.key === 'F2') {
        event.preventDefault();
        const shortcut = document.querySelector('[data-workspace-index]:hover')
            || document.activeElement?.closest('[data-workspace-index]');
        const item = workspaceItems[Number(shortcut?.dataset.workspaceIndex)];
        if (item) renameWorkspace(item, shortcut);
        else renameSelected();
    } else if (!editable && !event.ctrlKey && !event.metaKey && !event.altKey && event.key === 'Delete') {
        event.preventDefault();
        if (event.repeat) return;
        if (event.shiftKey) requestDelete();
        else moveToTrash();
    } else if (!editable && event.ctrlKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'z' && !undoTrash.hidden) {
        event.preventDefault();
        if (!event.repeat) void runTrash(true);
    } else if (!editable && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'x') {
        event.preventDefault();
        if (!cutButton.disabled) copySelected('move');
    } else if (!editable && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'c') {
        event.preventDefault();
        copySelected();
    } else if (!editable && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'v') {
        event.preventDefault();
        pasteCopied();
    } else if (!editable && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a') {
        event.preventDefault();
        selectAll();
    } else if (!editable && event.key === 'Escape') {
        clearSelection();
    } else if (!editable && !event.altKey && ['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown', ' '].includes(event.key)
        && (event.target === document.body || event.target === main || event.target.closest('.tauri-entry'))) {
        navigateSelection(event);
    } else if (!editable && (event.key === 'Backspace' || (event.altKey && event.key === 'ArrowLeft'))) {
        event.preventDefault();
        navigateHistory(-1);
    } else if (!editable && event.altKey && event.key === 'ArrowRight') {
        event.preventDefault();
        navigateHistory(1);
    } else if (!editable && event.altKey && event.key === 'ArrowUp') {
        event.preventDefault();
        void navigateUp();
    } else if (event.key === 'F5' || ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === 'r')) {
        event.preventDefault();
        void refreshDirectory();
    } else if (!editable && !event.defaultPrevented && !event.isComposing
        && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey
        && /^[a-z0-9_.-]$/i.test(event.key)
        && !event.target.closest('select, [role="menu"]') && !toolbarMenuTrigger) {
        const tab = activeTab();
        if (tab?.status !== 'ready' || [SETTINGS_LOCATION, PROPERTIES_LOCATION, NETWORK_LOCATION].includes(tab.path)) return;
        event.preventDefault();
        filterInput.textContent = tab.filter + event.key;
        filterInput.focus();
        window.getSelection()?.collapse(filterInput, filterInput.childNodes.length);
        updateFilter();
    }
});

function selectAll() {
    const tab = activeTab();
    if (!tab || tab.status !== 'ready') return;
    tab.visiblePaths.forEach(path => tab.selected.add(path));
    updateSelection(tab);
}

let locationEditTab = null;
let completionRequest = 0;
let completionTimer;
let completionIndex = -1;
const resolvingLocationMessage = 'Resolving network location…';

function clearLocationSuggestions() {
    completionRequest++;
    clearTimeout(completionTimer);
    completionIndex = -1;
    locationSuggestions.replaceChildren();
    locationSuggestions.classList.add('hidden');
    locationInput.setAttribute('aria-expanded', 'false');
    locationInput.removeAttribute('aria-activedescendant');
    if (message.textContent === resolvingLocationMessage) showListingStatus(activeTab());
}

function showLocationInput() {
    const tab = activeTab();
    if (!tab?.path) return;
    if (locationEditTab !== tab.id) locationInput.value = tab.path;
    locationEditTab = tab.id;
    breadcrumbs.classList.add('hidden');
    locationInput.classList.remove('hidden');
    locationInput.focus();
    locationInput.select();
}

function hideLocationInput() {
    if (locationEditTab === null) return;
    locationEditTab = null;
    clearLocationSuggestions();
    locationInput.classList.add('hidden');
    breadcrumbs.classList.remove('hidden');
}

function updateLocationSuggestion(index) {
    const options = locationSuggestions.children;
    completionIndex = index;
    for (let i = 0; i < options.length; i++) options[i].setAttribute('aria-selected', String(i === index));
    const selected = options[index];
    locationInput.setAttribute('aria-activedescendant', selected.id);
    selected.scrollIntoView({ block: 'nearest' });
}

async function submitLocation(value) {
    if (value === 'settings:') {
        hideLocationInput();
        openViewPreferences();
        return;
    }
    let path = value;
    if (/^file:/i.test(value)) {
        try {
            const uri = new URL(value);
            if (uri.username || uri.password || value.includes('?') || value.includes('#')) throw new Error('Invalid file URL');
            path = decodeURIComponent(uri.pathname);
            if (/^[A-Za-z]:/.test(homePath)) {
                path = uri.hostname ? '\\\\' + uri.hostname + path.replaceAll('/', '\\') : path.replace(/^\/(?=[A-Za-z]:)/, '').replaceAll('/', '\\');
            } else if (uri.hostname) {
                throw new Error('Remote file URL');
            }
            if (!validSessionPath(path)) throw new Error('Invalid file URL');
        } catch {
            showMessage('Enter a valid local file URL.', 'error');
            return;
        }
    }
    if (!validSessionPath(path)) {
        if (!providerURL(value)) {
            showMessage('Enter an absolute path or a location URL.', 'error');
            return;
        }
        clearLocationSuggestions();
        const request = completionRequest;
        showMessage(resolvingLocationMessage);
        try {
            path = await invoke('resolve_mounted_location', { address: value });
            if (request !== completionRequest) return;
            if (!validBrowsePath(path)) throw new Error('Network location is unavailable.');
        } catch (error) {
            if (request === completionRequest) showMessage(String(error?.message || error), 'error');
            return;
        }
    }
    hideLocationInput();
    navigate(path);
    main.focus({ preventScroll: true });
}

locationInput.addEventListener('blur', hideLocationInput);
locationInput.addEventListener('input', () => {
    clearLocationSuggestions();
    const value = locationInput.value;
    if (!validSessionPath(value) || locationEditTab === null) return;
    const request = completionRequest;
    completionTimer = setTimeout(async () => {
        try {
            const matches = await invoke('complete_location', { path: value });
            if (request !== completionRequest || !Array.isArray(matches)) return;
            for (const path of matches) {
                if (typeof path !== 'string') continue;
                const item = document.createElement('div');
                item.id = `location-suggestion-${locationSuggestions.children.length}`;
                item.setAttribute('role', 'option');
                item.textContent = path;
                item.addEventListener('pointerdown', event => event.preventDefault());
                item.addEventListener('click', () => submitLocation(path));
                locationSuggestions.append(item);
            }
            if (!locationSuggestions.children.length) return;
            const bounds = locationInput.getBoundingClientRect();
            locationSuggestions.style.top = `${bounds.bottom + 4}px`;
            locationSuggestions.style.left = `${bounds.left}px`;
            locationSuggestions.style.width = `${bounds.width}px`;
            locationSuggestions.classList.remove('hidden');
            locationInput.setAttribute('aria-expanded', 'true');
            updateLocationSuggestion(0);
        } catch (error) {
            if (request === completionRequest && error?.code === 'timedOut') showMessage(error.message, 'error');
        }
    }, 120);
});

locationInput.addEventListener('keydown', event => {
    const options = locationSuggestions.children;
    if (event.key === 'Enter') {
        event.preventDefault();
        event.stopPropagation();
        submitLocation(options[completionIndex]?.textContent ?? locationInput.value);
    } else if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        hideLocationInput();
        breadcrumbs.querySelector('.tauri-edit-location')?.focus({ preventScroll: true });
    } else if (options.length && ['ArrowUp', 'ArrowDown'].includes(event.key)) {
        event.preventDefault();
        const direction = event.key === 'ArrowUp' ? -1 : 1;
        updateLocationSuggestion((completionIndex + direction + options.length) % options.length);
    } else if (options.length && event.key === 'Tab' && !event.shiftKey && !event.ctrlKey) {
        event.preventDefault();
        locationInput.value = options[completionIndex].textContent;
        clearLocationSuggestions();
    }
});

function updateFilter() {
    const tab = activeTab();
    if (!tab) return;
    tab.filter = filterInput.textContent.replace(/\n/g, '');
    tab.scrollTop = 0;
    renderActiveTab();
    saveSession();
}
filterInput.addEventListener('input', updateFilter);
filterInput.addEventListener('focus', () => filterInput.classList.add('active'));
filterInput.addEventListener('blur', () => {
    if (!filterInput.textContent) filterInput.classList.remove('active');
});
filterInput.addEventListener('keydown', event => {
    if (event.key === 'ArrowDown') {
        const tab = activeTab();
        const firstPath = tab?.visiblePaths[0];
        const firstEntry = tab?.entries.find(entry => entry.path === firstPath);
        const firstCard = firstPath && [...main.querySelectorAll('.tauri-entry')]
            .find(card => card.dataset.path === firstPath);
        if (firstEntry && firstCard) {
            event.preventDefault();
            selectEntry(tab, firstEntry, event);
            firstCard.focus({ preventScroll: true });
            firstCard.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
        }
        return;
    }
    if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        const tab = activeTab();
        if (tab) tab.filter = '';
        renderActiveTab();
    }
});

hiddenToggle.addEventListener('click', () => setShowHidden(!showHidden));
viewToggle.addEventListener('click', () => setViewMode(viewMode === 'grid' ? 'list' : 'grid'));
const toolbarViewMenu = document.querySelector('#toolbar-view-menu');
let toolbarMenuTrigger = null;
function closeToolbarViewMenu(restoreFocus = false) {
    if (!toolbarMenuTrigger) return;
    const trigger = toolbarMenuTrigger;
    toolbarMenuTrigger = null;
    trigger.setAttribute('aria-expanded', 'false');
    toolbarViewMenu.hidden = true;
    if (restoreFocus) trigger.focus({ preventScroll: true });
}

function openToolbarViewMenu(trigger, select, apply) {
    if (toolbarMenuTrigger === trigger) {
        closeToolbarViewMenu(true);
        return;
    }
    closeToolbarViewMenu();
    toolbarMenuTrigger = trigger;
    trigger.setAttribute('aria-expanded', 'true');
    toolbarViewMenu.setAttribute('aria-label', trigger.getAttribute('aria-label'));
    toolbarViewMenu.replaceChildren(...Array.from(select.options, option => {
        const item = document.createElement('button');
        item.type = 'button';
        item.tabIndex = -1;
        item.className = option.selected ? 'menu-dropdown-item checked' : 'menu-dropdown-item';
        item.textContent = option.textContent;
        item.dataset.value = option.value;
        item.setAttribute('role', 'menuitemradio');
        item.setAttribute('aria-checked', String(option.selected));
        item.addEventListener('click', () => {
            apply(option.value);
            closeToolbarViewMenu(true);
        });
        return item;
    }));
    toolbarViewMenu.hidden = false;
    const bounds = trigger.getBoundingClientRect();
    toolbarViewMenu.style.left = `${Math.max(6, Math.min(bounds.left, innerWidth - toolbarViewMenu.offsetWidth - 6))}px`;
    const height = toolbarViewMenu.offsetHeight;
    toolbarViewMenu.style.top = `${bounds.bottom + height + 6 <= innerHeight
        ? bounds.bottom : Math.max(6, bounds.top - height)}px`;
    (toolbarViewMenu.querySelector('.checked') || toolbarViewMenu.firstElementChild).focus();
}

for (const [selector, select, apply] of [
    ['.tauri-sort-control', sortSelect, value => setSortMode(...value.split(':'))],
    ['.tauri-group-control', groupSelect, setGroupMode]
]) {
    const trigger = document.querySelector(selector);
    trigger.addEventListener('click', () => openToolbarViewMenu(trigger, select, apply));
    trigger.addEventListener('keydown', event => {
        if (event.key !== 'ArrowDown' || toolbarMenuTrigger === trigger) return;
        event.preventDefault();
        openToolbarViewMenu(trigger, select, apply);
    });
}
toolbarViewMenu.addEventListener('keydown', event => {
    event.stopPropagation();
    if (event.key === 'Tab') {
        closeToolbarViewMenu(true);
        return;
    }
    if (event.key === 'Escape') {
        event.preventDefault();
        closeToolbarViewMenu(true);
        return;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const items = [...toolbarViewMenu.children];
    const index = items.indexOf(document.activeElement);
    const step = event.key === 'ArrowUp' ? -1 : 1;
    items[event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
        : (index + step + items.length) % items.length].focus();
});
document.addEventListener('pointerdown', event => {
    if (toolbarMenuTrigger && !toolbarMenuTrigger.contains(event.target) && !toolbarViewMenu.contains(event.target)) {
        closeToolbarViewMenu();
    }
});
window.addEventListener('resize', () => closeToolbarViewMenu(true));
newFolderButton.addEventListener('click', createFolder);
renameButton.addEventListener('click', renameSelected);
cutButton.addEventListener('click', () => { if (!cutButton.disabled) copySelected('move'); });
copyButton.addEventListener('click', () => copySelected());
pasteButton.addEventListener('click', pasteCopied);
const archiveMenuActions = [
    ...archiveFormats.map(format => ({
        mode: 'compress', format, menu: document.querySelector(`[data-action="${format.action}"]`)
    })),
    { mode: 'extract', menu: archiveActions.extract.menu }
];
for (const [mode, { button }] of Object.entries(archiveActions)) {
    button.addEventListener('click', () => archiveSelected(mode));
}
for (const { mode, menu, format } of archiveMenuActions) {
    const run = () => archiveSelected(mode, format);
    menu.addEventListener('click', run);
    menu.addEventListener('keydown', event => {
        if (!['Enter', ' '].includes(event.key)) return;
        event.preventDefault();
        run();
    });
}
document.querySelector('.tauri-conflict-skip').addEventListener('click', () => applyConflictChoices(false));
document.querySelector('.tauri-conflict-overwrite').addEventListener('click', () => applyConflictChoices(true));
document.querySelector('.tauri-conflict-cancel').addEventListener('click', () => conflictDialog.close());
for (const dialog of document.querySelectorAll('dialog')) {
    if (dialog !== conflictDialog) dialog.addEventListener('close', showNextCopyConflicts);
}
conflictDialog.addEventListener('close', () => {
    if (conflictDialog.open) return;
    const tab = activeTab();
    if (conflictSession && tab === conflictSession.tab && ownsRequest(tab, conflictSession.ownerPath, conflictSession.requestId)
        && message.dataset.state === 'warning' && message.textContent === conflictSession.warning) {
        showListingStatus(tab, false);
    }
    conflictDetails.disconnect();
    conflictSession = null;
    updateActionButtons();
    showNextCopyConflicts();
    main.querySelector('.tauri-entry')?.focus();
    startWaitingTransfers();
});
deleteForm.addEventListener('submit', event => event.preventDefault());
document.querySelector('.tauri-delete-confirm').addEventListener('click', submitDelete);
trashButton.addEventListener('click', moveToTrash);
for (const [item, action] of [[undoTrash, () => runTrash(true)], [trashMenu, moveToTrash], [deleteMenu, requestDelete]]) {
    item.addEventListener('click', event => {
        event.stopPropagation();
        if (item.classList.contains('disabled')) return;
        const menu = item.closest('.menu-item');
        menu.classList.remove('open');
        menu.focus();
        action();
    });
    item.addEventListener('keydown', event => {
        if (event.key === 'Enter' || event.key === ' ') {
            event.preventDefault();
            item.click();
        }
    });
}
document.querySelector('.tauri-delete-cancel').addEventListener('click', () => deleteDialog.close());
deleteDialog.addEventListener('close', () => {
    if (deleteDialog.open) return;
    const confirmation = deleteConfirmation;
    deleteConfirmation = null;
    if (confirmation?.returnFocus?.isConnected && document.activeElement === document.body) confirmation.returnFocus.focus();
});

document.addEventListener('focusin', event => {
    if (renameSession && !event.target.closest('.tauri-inline-rename')) closeInlineRename(false);
});

for (const preferences of [viewDialog, settingsView]) {
    for (const select of preferences.querySelectorAll('.tauri-grid-size, .tauri-list-size')) {
        for (const size of iconSizes) {
            const option = document.createElement('option');
            option.value = size; option.textContent = `${size} px`; select.append(option);
        }
    }
    for (const mode of ['grid', 'list']) {
        const fieldset = preferences.querySelector(`.tauri-${mode}-columns`);
        for (const column of columns) {
            const label = document.createElement('label');
            const input = document.createElement('input');
            input.type = 'checkbox'; input.value = column.key;
            input.disabled = column.key === 'name';
            input.addEventListener('change', () => setVisibleColumns(mode, fieldset));
            const text = document.createTextNode(column.label + (preferences === settingsView && input.disabled ? ' (always visible)' : ''));
            if (preferences === settingsView) label.append(text, input);
            else label.append(input, text);
            fieldset.append(label);
        }
    }
}
function setAppearancePreference(key, value) {
    rememberView();
    if (key === 'theme') themePreference = value;
    else if (key === 'gridSize') gridIconSize = value;
    else listIconSize = value;
    applyViewPreferences();
    renderActiveTab();
    savePreference(preferenceKeys[key], value);
}
for (const [selector, key] of [['.tauri-theme-select', 'theme'], ['.tauri-grid-size', 'gridSize'], ['.tauri-list-size', 'listSize']]) {
    for (const preferences of [viewDialog, settingsView]) {
        const select = preferences.querySelector(selector);
        select.addEventListener('change', () => setAppearancePreference(key, select.value));
    }
}
for (const [name, source, change] of [
    ['view', null, input => setViewMode(input.value)],
    ['sort', null, input => setSortMode(input.value, sortDirection)],
    ['direction', null, input => setSortMode(sortBy, input.value)],
    ['group', groupSelect, input => setGroupMode(input.value)],
    ['hidden', null, input => setShowHidden(input.checked)]
]) {
    const input = settingsView.querySelector(`[name="${name}"]`);
    if (source) input.append(...Array.from(source.options, option => option.cloneNode(true)));
    input.addEventListener('change', () => change(input));
}
for (const { key, label } of columns) settingsView.querySelector('[name="sort"]').add(new Option(label, key));
for (const key of Object.keys(extraPreferenceDefaults)) {
    const input = settingsView.querySelector(`[name="${key}"]`);
    input.addEventListener('change', () => {
        savePreference(preferenceKeys[key], String(input.checked));
        applyExtraPreferences();
        renderActiveTab();
    });
}
applyExtraPreferences();
main.addEventListener('wheel', event => {
    if (!extraPreferences.wheelResize || !event.ctrlKey || !event.deltaY || activeTab()?.status !== 'ready' || document.querySelector('dialog[open]')) return;
    const key = viewMode === 'list' ? 'listSize' : 'gridSize';
    const current = viewMode === 'list' ? listIconSize : gridIconSize;
    const next = iconSizes[iconSizes.indexOf(current) - Math.sign(event.deltaY)];
    if (next) setAppearancePreference(key, next);
}, { passive: true });
function openViewPreferences() {
    if (settingsButton.disabled || viewDialog.open) return;
    applyViewPreferences(); viewDialog.showModal(); updateActionButtons(); themeSelect.focus();
}
function renderNetworkShares() {
    if (windowsNetwork()) {
        for (const option of Array.from(networkProtocol.options)) {
            if (option.value !== 'smb') option.remove();
        }
        networkView.querySelector('#tauri-network-address-help').textContent =
            'Enter server/share, a UNC path, or an SMB URL. Windows can prompt for credentials.';
        browseServerForm.hidden = false;
    }
    renderSavedNetworkShares();
    const list = networkView.querySelector('.tauri-mounted-shares');
    const shares = devices.filter(device => device.kind === 'network' && device.mounted);
    networkView.querySelector('.tauri-network-empty').hidden = shares.length > 0;
    list.replaceChildren();
    for (const share of shares) {
        const row = document.createElement('li');
        const open = document.createElement('button');
        const details = document.createElement('div');
        const name = document.createElement('strong');
        const endpoint = URL.canParse(share.unmountId) ? new URL(share.unmountId) : null;
        name.textContent = deviceDisplayName(share);
        details.className = 'tauri-network-share-details';
        details.append(name);
        const location = endpoint?.host
            ? `${endpoint.protocol}//${endpoint.host}${endpoint.pathname}`
            : share.rootPath || share.path;
        if (location) {
            const address = document.createElement('span');
            address.textContent = location;
            address.title = location;
            details.append(address);
        }
        open.type = 'button';
        open.textContent = 'Open';
        open.setAttribute('aria-label', `Open ${name.textContent}`);
        open.title = share.path || 'No browseable location is available';
        open.disabled = !validBrowsePath(share.path);
        open.addEventListener('click', () => {
            const tab = tabs.find(tab => tab.path === share.path);
            if (tab) activateTab(tab.id);
            else createTab(share.path);
        });
        row.append(details, open);
        if (share.unmountId) {
            const disconnect = document.createElement('button');
            disconnect.type = 'button';
            disconnect.textContent = 'Disconnect';
            disconnect.setAttribute('aria-label', `Disconnect ${name.textContent}`);
            disconnect.addEventListener('click', async () => {
                if (deviceMount || deviceUnmount) return;
                disconnect.disabled = true;
                await unmountSidebarDevice(share);
                if (disconnect.isConnected) disconnect.disabled = false;
            });
            row.append(disconnect);
        }
        list.append(row);
    }
}

function openNetwork() {
    createTab(NETWORK_LOCATION);
    focusActiveTab();
}

const networkForm = networkView.querySelector('form');
const networkConnectionStatus = networkView.querySelector('.tauri-network-status');
let networkStatusTimer;
const networkAddress = networkForm.elements.server;
const networkProtocol = networkForm.elements.protocol;
const networkUsername = networkForm.elements.username;
const networkPassword = networkForm.elements.password;
const networkSshKey = networkView.querySelector('#tauri-network-ssh-key');
const saveNetworkConnection = networkForm.elements.saveConnection;
const networkProfilesKey = 'sfm.network.profiles';
function readNetworkProfiles() {
    try {
        const profiles = JSON.parse(configValue(networkProfilesKey) ?? '{}');
        const entries = Array.isArray(profiles)
            ? profiles.map(address => [address, false])
            : Object.entries(profiles);
        return new Map(entries.filter(([address, reconnect]) =>
            typeof reconnect === 'boolean' && providerURL(address)));
    } catch {
        return new Map();
    }
}

function saveNetworkProfiles(profiles) {
    return new Promise((resolve, reject) => {
        setConfigValue(networkProfilesKey, JSON.stringify(Object.fromEntries(profiles)), reject, () => {
            renderDevices();
            resolve();
        });
    });
}

function windowsNetwork() {
    return navigator.platform.startsWith('Win') || /^[A-Za-z]:[\\/]/.test(filesystemPath);
}

function windowsSmbInput(value) {
    if (!value.startsWith('\\\\')) return value;
    const [host, ...segments] = value.slice(2).split(/[\\/]/);
    const path = segments.map(encodeURIComponent).join('/');
    return `smb://${host}${segments.length ? '/' + path : ''}`;
}

function networkEndpointMatches(root, endpoint, allowDescendant = false) {
    if (root.protocol !== endpoint.protocol || root.hostname.toLowerCase() !== endpoint.hostname.toLowerCase()) return false;
    const defaultPort = root.protocol === 'smb:' ? '445' : '';
    if ((root.port || defaultPort) !== (endpoint.port || defaultPort)) return false;
    const normalize = url => {
        const path = url.pathname.replace(/\/+$/, '');
        if (url.protocol !== 'smb:') return path;
        // GVFS can lowercase the SMB share name while folders retain their case.
        return windowsNetwork() ? path.toLowerCase() : path.replace(/^\/[^/]+/, share => share.toLowerCase());
    };
    const from = normalize(root);
    const to = normalize(endpoint);
    return from === to || (allowDescendant && to.startsWith(`${from}/`));
}

function savedNetworkAddress(path) {
    const endpoint = providerURL(windowsSmbInput(path));
    if (!endpoint) return null;
    let match = null;
    for (const address of readNetworkProfiles().keys()) {
        const root = providerURL(address);
        if (!root || (endpoint.username && root.username !== endpoint.username)
            || !networkEndpointMatches(root, endpoint, true)) continue;
        if (!match || root.pathname.length > new URL(match).pathname.length) match = address;
    }
    return match;
}

const pendingSavedConnections = new Map();

function savedNetworkEndpoint(address) {
    const endpoint = providerURL(address);
    return endpoint && endpoint.protocol !== 'mtp:' && (!windowsNetwork() || endpoint.protocol === 'smb:')
        ? endpoint : null;
}

async function reconnectSavedProfiles() {
    // Native device operations run one at a time.
    for (const address of readNetworkProfiles().keys()) {
        const endpoint = savedNetworkEndpoint(address);
        if (!endpoint) continue;
        try {
            if (!mountedNetworkDevices(endpoint).length) await connectSavedProfile(address, true);
        } catch {
            // Unavailable shares can still be connected manually, with authentication.
            continue;
        }
        for (const tab of tabs) {
            if (tab.savedNetworkAddress === address && tab.status === 'network-disconnected' && tab.requestId === 0) {
                void loadDirectory(tab, tab.path, { addHistory: false, historyIndex: tab.historyIndex, restore: true });
            }
        }
    }
}

function connectSavedProfile(address, reconnect = false) {
    if (pendingSavedConnections.has(address)) return pendingSavedConnections.get(address);
    const pending = invoke('connect_network', { address, ...(reconnect && { reconnect }) }).then(async path => {
        if (!validBrowsePath(path)) throw new Error('A browseable location is unavailable.');
        await refreshDevices();
        return path;
    }).finally(() => {
        pendingSavedConnections.delete(address);
        renderSavedNetworkShares();
        renderDevices();
    });
    pendingSavedConnections.set(address, pending);
    renderDevices();
    return pending;
}

function showNetworkConnectionStatus(text, state) {
    clearTimeout(networkStatusTimer);
    networkConnectionStatus.textContent = text;
    networkConnectionStatus.dataset.state = state;
}

function renderSavedNetworkShares() {
    const list = networkView.querySelector('.tauri-saved-shares');
    const selected = list.contains(document.activeElement) ? document.activeElement.dataset.savedAddress : null;
    list.replaceChildren();
    for (const address of readNetworkProfiles().keys()) {
        const endpoint = savedNetworkEndpoint(address);
        if (!endpoint) continue;
        const row = document.createElement('li');
        const details = document.createElement('div');
        details.className = 'tauri-network-share-details';
        const name = document.createElement('strong');
        const label = `${endpoint.host}${endpoint.pathname}`;
        name.textContent = label;
        details.append(name);
        const open = document.createElement('button');
        open.type = 'button';
        open.textContent = 'Open';
        open.setAttribute('aria-label', `Open saved connection ${label}`);
        open.dataset.savedAddress = address;
        open.disabled = pendingSavedConnections.has(address);
        open.addEventListener('click', async () => {
            const owner = activeTab();
            open.disabled = true;
            showNetworkConnectionStatus('Connecting…', 'pending');
            try {
                const path = mountedNetworkLocation(endpoint) || await connectSavedProfile(address);
                showNetworkConnectionStatus('', '');
                if (activeTab() === owner && owner.path === NETWORK_LOCATION) {
                    const existing = tabs.find(tab => tab.path === path && tab.status === 'ready');
                    if (existing) activateTab(existing.id);
                    else createTab(path);
                }
            } catch (error) {
                showNetworkConnectionStatus(`Could not connect: ${error?.message || String(error)}`, 'error');
            } finally {
                open.disabled = false;
            }
        });
        const remove = document.createElement('button');
        remove.type = 'button';
        remove.textContent = 'Forget';
        remove.setAttribute('aria-label', `Forget saved connection ${label}`);
        remove.addEventListener('click', async () => {
            const profiles = readNetworkProfiles();
            profiles.delete(address);
            try {
                await saveNetworkProfiles(profiles);
                renderSavedNetworkShares();
                networkAddress.focus();
            } catch (error) {
                showNetworkConnectionStatus(`Could not save connection settings: ${error?.message || String(error)}`, 'error');
            }
        });
        row.append(details, open, remove);
        list.append(row);
        if (selected === address) open.focus({ preventScroll: true });
    }
    list.parentElement.hidden = !list.childElementCount;
}

function updateNetworkOptions(pending = false) {
    networkAddress.readOnly = pending;
    networkProtocol.disabled = pending;
    networkUsername.disabled = pending || networkProtocol.value === 'nfs';
    networkPassword.disabled = pending || ['nfs', 'sftp'].includes(networkProtocol.value);
    networkPassword.closest('label').hidden = ['nfs', 'sftp'].includes(networkProtocol.value);
    networkSshKey.hidden = networkProtocol.value !== 'sftp';
    saveNetworkConnection.disabled = pending;
}

const networkModes = networkView.querySelectorAll('[data-network-mode]');
const browseList = networkView.querySelector('.tauri-network-discovered');
const browseStatus = networkView.querySelector('.tauri-network-browse-status');
const browseGroups = [];
const browseServers = new Map();
const browseServerForm = networkView.querySelector('.tauri-network-browse-server');
let browseStarted = false;
let browseHeaderKey;

function switchNetworkMode(mode) {
    for (const button of networkModes) {
        const selected = button.dataset.networkMode === mode;
        button.setAttribute('aria-selected', selected);
        button.tabIndex = selected ? 0 : -1;
        networkView.querySelector(`#${button.getAttribute('aria-controls')}`).hidden = !selected;
    }
    if (mode === 'browse') {
        if (!browseStarted) void loadNetworkBrowse();
        renderNetworkBrowse();
    }
}

function addNetworkGroup(label) {
    const section = document.createElement('section');
    section.className = 'tauri-group';
    section.setAttribute('aria-label', label);
    const heading = document.createElement('h2');
    heading.className = 'tauri-group-heading';
    heading.textContent = label;
    const status = document.createElement('p');
    status.setAttribute('role', 'status');
    const items = document.createElement('div');
    section.append(heading, status, items);
    browseList.append(section);
    const group = { status, items, entries: [] };
    browseGroups.push(group);
    return group;
}

function renderNetworkBrowse() {
    const tab = activeTab();
    if (tab?.path !== NETWORK_LOCATION || networkModes[1].getAttribute('aria-selected') !== 'true') return;
    const filter = tab.filter.toLocaleLowerCase();
    const viewKey = JSON.stringify([viewMode, sortBy, sortDirection, filter, showHidden, gridColumns, listColumns]);
    browseList.dataset.view = viewMode;
    if (browseHeaderKey !== viewKey) {
        browseHeaderKey = viewKey;
        browseList.querySelector('.tauri-list-header')?.remove();
        if (viewMode === 'list') browseList.prepend(makeListHeader());
    }
    for (const group of browseGroups) {
        const { items, entries } = group;
        if (group.viewKey === viewKey && group.renderedEntries === entries) continue;
        group.viewKey = viewKey;
        group.renderedEntries = entries;
        for (const icon of items.querySelectorAll('.tauri-icon-wrap')) nativeIconObserver?.unobserve(icon);
        const viewClass = viewMode === 'grid' ? 'grid_view grid3' : 'list_view';
        items.className = `tauri-group-items ${viewClass}`;
        const visible = entries.filter(entry =>
            (showHidden || !entry.name.startsWith('.')) && entry.name.toLocaleLowerCase().includes(filter)
        );
        items.replaceChildren(...sortFiles(visible).map(entry => {
            const card = makeEntryCard(entry, 'tauri-network-card');
            card.addEventListener('click', () => openDiscoveredLocation(entry.path));
            return card;
        }));
    }
}

function networkShareEntry({ name, address }) {
    return { name, path: address, location: address, isDirectory: true };
}

function networkServerGroup(address, label = new URL(address).hostname.toLowerCase()) {
    const key = new URL(address).host.toLowerCase();
    let group = browseServers.get(key);
    if (!group) {
        group = addNetworkGroup(label);
        group.status.classList.add('tauri-loading');
        group.status.textContent = 'Looking for shares…';
        browseServers.set(key, group);
    }
    return group;
}

async function loadServerShares(address, group) {
    if (group.pending) return group.pending;
    group.status.textContent = 'Looking for shares…';
    group.pending = (async () => {
        try {
            const shares = await invoke('browse_network', { server: address });
            group.entries = shares.filter(entry => !entry.server).map(networkShareEntry);
            group.status.textContent = group.entries.length ? '' : 'No shares found.';
            renderNetworkBrowse();
        } catch (error) {
            group.status.textContent = `Could not load shares: ${error?.message || String(error)}`;
        } finally {
            group.status.classList.remove('tauri-loading');
            group.pending = null;
        }
    })();
    return group.pending;
}

browseServerForm.addEventListener('submit', async event => {
    event.preventDefault();
    const input = browseServerForm.elements.host;
    const button = browseServerForm.querySelector('button');
    const status = browseServerForm.querySelector('.tauri-network-browse-host-status');
    let uri;
    try {
        const value = windowsSmbInput(input.value.trim());
        uri = new URL(/^smb:\/\//i.test(value) ? value : `smb://${value}`);
        if (!uri.hostname || !['', '/'].includes(uri.pathname) || uri.username || uri.password
            || uri.search || uri.hash || (uri.port && uri.port !== '445')) throw new Error();
    } catch {
        status.textContent = 'Enter an SMB server without a share or credentials.';
        return;
    }
    status.textContent = '';
    button.disabled = true;
    const address = uri.href;
    const group = networkServerGroup(address);
    renderNetworkBrowse();
    try {
        await loadServerShares(address, group);
    } finally {
        button.disabled = false;
    }
});

async function loadNetworkBrowse() {
    browseStarted = true;
    browseStatus.classList.add('tauri-loading');
    browseStatus.textContent = 'Looking for network locations…';
    try {
        const entries = await invoke('browse_network', { server: null });
        browseStatus.classList.remove('tauri-loading');
        browseStatus.textContent = entries.length ? '' : 'No network locations found.';
        const servers = [];
        const directGroups = new Map();
        for (const entry of entries) {
            if (entry.server) {
                servers.push({ address: entry.address, group: networkServerGroup(entry.address, entry.name.toLowerCase()) });
            } else {
                const label = new URL(entry.address).hostname.toLowerCase();
                if (!directGroups.has(label)) directGroups.set(label, addNetworkGroup(label));
                directGroups.get(label).entries.push(networkShareEntry(entry));
            }
        }
        renderNetworkBrowse();

        const queue = servers.values();
        const loadShares = async () => {
            for (const { address, group } of queue) await loadServerShares(address, group);
        };
        await Promise.all(servers.slice(0, 3).map(loadShares));
    } catch (error) {
        browseStatus.classList.remove('tauri-loading');
        browseStatus.textContent = `Could not browse the network: ${error?.message || String(error)}`;
    }
}

function mountedNetworkDevices(endpoint) {
    if (!endpoint) return [];
    return devices.filter(device => {
        if (device.kind !== 'network' || !device.mounted) return false;
        const root = providerURL(windowsSmbInput(device.rootPath || '')) || providerURL(device.unmountId)
            || providerURL(windowsSmbInput(device.path || ''));
        return root && networkEndpointMatches(root, endpoint);
    });
}

function mountedNetworkLocation(endpoint) {
    const mounted = mountedNetworkDevices(endpoint).filter(device => validBrowsePath(device.path));
    return mounted.length === 1 || (windowsNetwork() && mounted.length > 0) ? mounted[0].path : null;
}

function openDiscoveredLocation(address) {
    const endpoint = new URL(address);
    const path = mountedNetworkLocation(endpoint);
    if (path) {
        const tab = tabs.find(tab => tab.path === path);
        if (tab) activateTab(tab.id);
        else createTab(path);
        return;
    }
    if (networkAddress.readOnly) {
        browseStatus.textContent = 'Wait for the current connection to finish before selecting a location.';
        return;
    }
    switchNetworkMode('connect');
    if (networkAddress.value !== address) {
        networkAddress.value = address;
        networkUsername.value = '';
        networkPassword.value = '';
        networkProtocol.value = endpoint.protocol.slice(0, -1);
        networkProtocol.dispatchEvent(new Event('change'));
        clearTimeout(networkStatusTimer);
        networkConnectionStatus.textContent = '';
        delete networkConnectionStatus.dataset.state;
    }
    networkAddress.focus();
}

for (const [index, button] of networkModes.entries()) {
    button.addEventListener('click', () => switchNetworkMode(button.dataset.networkMode));
    button.addEventListener('keydown', event => {
        const next = {
            ArrowLeft: (index - 1 + networkModes.length) % networkModes.length,
            ArrowRight: (index + 1) % networkModes.length,
            Home: 0,
            End: networkModes.length - 1
        }[event.key];
        if (next === undefined) return;
        event.preventDefault();
        event.stopPropagation();
        switchNetworkMode(networkModes[next].dataset.networkMode);
        networkModes[next].focus();
    });
}
saveNetworkConnection.addEventListener('change', () => updateNetworkOptions());
networkProtocol.addEventListener('change', () => {
    networkAddress.placeholder = {
        smb: 'server/share', sftp: 'server:2222/folder', afp: 'server/volume',
        ftp: 'server/folder', nfs: 'server/export', davs: 'server/files', dav: 'server/files'
    }[networkProtocol.value];
    updateNetworkOptions();
});

networkForm.addEventListener('submit', async event => {
    event.preventDefault();
    const form = event.currentTarget;
    const button = form.querySelector('button[type="submit"]');
    const status = networkConnectionStatus;
    if (button.disabled) return;
    clearTimeout(networkStatusTimer);
    const rawAddress = networkAddress.value.trim();
    const server = windowsNetwork() ? windowsSmbInput(rawAddress) : rawAddress;
    if (!server) {
        status.dataset.state = 'error';
        status.textContent = 'Enter a server address.';
        networkAddress.focus();
        return;
    }
    const username = networkUsername.value.trim();
    let address;
    try {
        const uri = new URL(/^[a-z][a-z\d+.-]*:\/\//i.test(server) ? server : `${networkProtocol.value}://${server}`);
        if (!savedNetworkEndpoint(uri.href)) throw new Error();
        if (uri.protocol === 'nfs:') uri.username = '';
        else if (username && !networkUsername.disabled) uri.username = encodeURIComponent(username);
        address = uri.href;
    } catch {
        status.dataset.state = 'error';
        status.textContent = 'Enter a valid server address and username.';
        networkAddress.focus();
        return;
    }
    updateNetworkOptions(true);
    button.disabled = true;
    status.dataset.state = 'pending';
    status.textContent = 'Connecting…';
    try {
        const password = ['nfs:', 'sftp:'].includes(new URL(address).protocol) ? '' : networkPassword.value;
        networkPassword.value = '';
        const path = await invoke('connect_network', { address, ...(password && { password }) });
        status.dataset.state = 'success';
        status.textContent = validBrowsePath(path) ? 'Connected.' : 'Connected. A browseable location is unavailable.';
        scheduleDeviceRefresh();
        const profiles = readNetworkProfiles();
        if (saveNetworkConnection.checked || profiles.has(address)) {
            if (saveNetworkConnection.checked) profiles.set(address, false);
            else profiles.delete(address);
            try {
                await saveNetworkProfiles(profiles);
                renderSavedNetworkShares();
            } catch {
                status.dataset.state = 'warning';
                status.textContent += ' Could not save the connection settings.';
            }
        }
    } catch (error) {
        status.dataset.state = 'error';
        status.textContent = `Could not connect: ${error?.message || String(error)}`;
    } finally {
        updateNetworkOptions();
        button.disabled = false;
        if (status.dataset.state === 'success') {
            networkStatusTimer = setTimeout(() => {
                status.textContent = '';
                delete status.dataset.state;
            }, 4000);
        }
    }
});

const connectMenu = document.querySelector('[data-action="connect"]');
connectMenu.addEventListener('click', event => {
    event.stopPropagation();
    connectMenu.closest('.menu-item').classList.remove('open');
    openNetwork();
    switchNetworkMode('connect');
    networkAddress.focus();
});
connectMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    connectMenu.click();
});

function openSettingsTab() {
    createTab(SETTINGS_LOCATION);
    focusActiveTab();
}
settingsButton.addEventListener('click', openSettingsTab);
const settingsMenu = document.querySelector('[data-action="settings"]');
settingsMenu.addEventListener('click', event => {
    event.stopPropagation();
    settingsMenu.closest('.menu-item').classList.remove('open');
    openSettingsTab();
});
settingsMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    settingsMenu.click();
});
document.querySelector('.tauri-view-close').addEventListener('click', () => viewDialog.close());
viewDialog.addEventListener('close', () => { updateActionButtons(); settingsButton.focus(); });
systemTheme.addEventListener('change', () => {
    if (themePreference === 'system' && desktopColorScheme === null) applyTheme();
});
applyViewPreferences();

main.addEventListener('scroll', () => {
    renderVirtualRows();
    positionRenameEditor();
    rememberView();
    clearTimeout(sessionSaveTimer);
    sessionSaveTimer = setTimeout(saveSession, 150);
}, { passive: true });
new ResizeObserver(() => {
    if (virtualView) {
        main.scrollTop = layoutVirtualRows(main.scrollTop);
        renderVirtualRows();
    }
    positionRenameEditor();
}).observe(main);
window.addEventListener('pagehide', () => { rememberView(); saveSession(); });

window.addEventListener('storage', event => {
    if (nativeConfig || event.storageArea !== localStorage) return;
    if (event.key === workspaceKey || event.key === null) {
        workspaceItems = readWorkspace();
        renderWorkspace();
        renderDashboardWorkspace();
        void updateDashboards();
    }
    if (event.key === null || Object.keys(extraPreferenceDefaults).some(key => preferenceKeys[key] === event.key)) {
        applyExtraPreferences();
        renderActiveTab();
    }
    if (event.key === preferenceKeys.sidebarWidth || event.key === null) {
        sidebarWidth = readSidebarWidth();
        applySidebarWidth();
    }
    if (event.key === preferenceKeys.sidebarExpanded || event.key === null) {
        restoreSidebarExpanded();
    }
    if (event.key === null || ['theme', 'gridSize', 'listSize', 'gridColumns', 'listColumns'].some(key => event.key === preferenceKeys[key])) {
        themePreference = readPreference(preferenceKeys.theme, themes, 'system');
        gridIconSize = readPreference(preferenceKeys.gridSize, iconSizes, '48');
        listIconSize = readPreference(preferenceKeys.listSize, iconSizes, '24');
        gridColumns = readColumns(preferenceKeys.gridColumns, defaultGridColumns);
        listColumns = readColumns(preferenceKeys.listColumns, defaultListColumns);
        rememberView(); applyViewPreferences(); renderActiveTab();
    }
    if (event.key === preferenceKeys.hidden || event.key === null) {
        setShowHidden(readPreference(preferenceKeys.hidden, ['true', 'false'], 'true') === 'true', false);
    }
    if (event.key === preferenceKeys.view || event.key === null) {
        setViewMode(readPreference(preferenceKeys.view, ['grid', 'list'], 'grid'), false);
    }
    if (event.key === preferenceKeys.group || event.key === null) {
        setGroupMode(readPreference(preferenceKeys.group, ['None', 'Type', 'Date Modified', 'Size'], 'None'), false);
    }
    if (event.key === preferenceKeys.sort || event.key === null) {
        const [field, direction] = readPreference(preferenceKeys.sort, sortOptions, 'mtime:desc').split(':');
        setSortMode(field, direction, false);
    }
});

function restoreSidebarExpanded() {
    setSidebarExpanded(readPreference(preferenceKeys.sidebarExpanded, ['true', 'false'], 'true') === 'true');
}

function setSidebarExpanded(expanded, persist = false) {
    if (!expanded && document.activeElement?.matches('.sidebar_draghandle, .sidebar .tauri-device-unmount, .sidebar .tauri-place input')) {
        sidebar.querySelector('.tauri-place:enabled')?.focus({ preventScroll: true });
    }
    sidebarExpanded = expanded;
    sidebar.classList.toggle('tauri-minibar', !expanded);
    sidebarHandle.hidden = !expanded;
    sidebarMenu.classList.toggle('checked', expanded);
    sidebarMenu.setAttribute('aria-checked', String(expanded));
    applySidebarWidth();
    if (persist) savePreference(preferenceKeys.sidebarExpanded, String(expanded));
}

function readSidebarWidth() {
    try {
        const width = Number(configValue(preferenceKeys.sidebarWidth));
        if (Number.isInteger(width) && width >= MIN_SIDEBAR_WIDTH && width <= MAX_SIDEBAR_WIDTH) return width;
    } catch {
        // The sidebar remains usable when preference storage is unavailable.
    }
    return 220;
}

function clampSidebarWidth(width) {
    const inset = parseFloat(getComputedStyle(sidebar).marginLeft);
    const max = Math.max(MIN_SIDEBAR_WIDTH, Math.min(MAX_SIDEBAR_WIDTH,
        sidebar.parentElement.clientWidth - inset - sidebarHandle.offsetWidth - MIN_WORKSPACE_WIDTH));
    return Math.round(Math.max(MIN_SIDEBAR_WIDTH, Math.min(max, width)));
}

function applySidebarWidth() {
    const width = clampSidebarWidth(sidebarWidth);
    sidebar.style.setProperty('--sidebar-width', `${width}px`);
    sidebarHandle.setAttribute('aria-valuemin', String(MIN_SIDEBAR_WIDTH));
    sidebarHandle.setAttribute('aria-valuemax', String(clampSidebarWidth(MAX_SIDEBAR_WIDTH)));
    sidebarHandle.setAttribute('aria-valuenow', String(width));
    sidebarHandle.setAttribute('aria-valuetext', `${width} pixels`);
}

let sidebarDrag = null;
sidebarHandle.addEventListener('pointerdown', event => {
    if (event.button !== 0 || sidebarDrag) return;
    event.preventDefault();
    sidebarHandle.focus({ preventScroll: true });
    sidebarDrag = { id: event.pointerId, x: event.clientX, start: sidebar.offsetWidth, previous: sidebarWidth };
    sidebarHandle.classList.add('is-resizing');
    document.documentElement.classList.add('tauri-sidebar-resizing');
    sidebarHandle.setPointerCapture(event.pointerId);
});
sidebarHandle.addEventListener('pointermove', event => {
    if (sidebarDrag?.id !== event.pointerId) return;
    const width = clampSidebarWidth(sidebarDrag.start + event.clientX - sidebarDrag.x);
    sidebarWidth = width === sidebarDrag.start ? sidebarDrag.previous : width;
    applySidebarWidth();
});
sidebarHandle.addEventListener('pointerup', event => {
    if (sidebarDrag?.id !== event.pointerId) return;
    if (sidebarWidth !== sidebarDrag.previous) savePreference(preferenceKeys.sidebarWidth, String(sidebarWidth));
    sidebarDrag = null;
    sidebarHandle.classList.remove('is-resizing');
    document.documentElement.classList.remove('tauri-sidebar-resizing');
});
sidebarHandle.addEventListener('lostpointercapture', event => {
    if (sidebarDrag?.id !== event.pointerId) return;
    sidebarWidth = sidebarDrag.previous;
    sidebarDrag = null;
    sidebarHandle.classList.remove('is-resizing');
    document.documentElement.classList.remove('tauri-sidebar-resizing');
    applySidebarWidth();
});
sidebarHandle.addEventListener('keydown', event => {
    if (event.altKey || event.ctrlKey || event.metaKey || !['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    const width = event.key === 'Home' ? MIN_SIDEBAR_WIDTH : event.key === 'End' ? MAX_SIDEBAR_WIDTH
        : sidebar.offsetWidth + (event.key === 'ArrowLeft' ? -10 : 10);
    sidebarWidth = clampSidebarWidth(width);
    applySidebarWidth();
    savePreference(preferenceKeys.sidebarWidth, String(sidebarWidth));
});
window.addEventListener('resize', applySidebarWidth);
window.addEventListener('focus', scheduleDeviceRefresh);
for (const pane of [sidebar, main]) {
    const hideScrollbar = () => pane.classList.remove('scrollbar-visible');
    pane.addEventListener('pointermove', () => pane.classList.add('scrollbar-visible'));
    pane.addEventListener('pointerleave', hideScrollbar);
    document.documentElement.addEventListener('pointerleave', hideScrollbar);
    window.addEventListener('blur', hideScrollbar);
}
window.addEventListener('pagehide', () => {
    clearTimeout(deviceRefreshTimer);
    clearInterval(devicePollTimer);
    void stopWatchingDevices?.().catch(() => {});
    void stopWatchingFileDrops?.().catch(() => {});
    void stopWatchingSystemTheme?.().catch(() => {});
    void stopWatchingIconTheme?.().catch(() => {});
    directoryWatch?.close();
});
restoreSidebarExpanded();

document.querySelector('.titlebar-min').addEventListener('click', () => invoke('minimize_window'));
document.querySelector('.titlebar-max').addEventListener('click', () => invoke('toggle_maximize'));
async function closeAppWindow() {
    if (nativeConfig) {
        rememberView();
        saveSession();
        await configWrites;
    }
    await invoke('close_window');
}
document.querySelector('.titlebar-close').addEventListener('click', closeAppWindow);
const addWorkspaceMenu = document.querySelector('[data-action="add-workspace"]');
addWorkspaceMenu.addEventListener('click', event => {
    event.stopPropagation();
    if (addWorkspaceMenu.getAttribute('aria-disabled') === 'true') return;
    const menu = addWorkspaceMenu.closest('.menu-item');
    menu.classList.remove('open');
    menu.focus();
    addToWorkspace(activeTab());
});
addWorkspaceMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    addWorkspaceMenu.click();
});
terminalMenu.addEventListener('click', event => {
    event.stopPropagation();
    if (terminalMenu.getAttribute('aria-disabled') === 'true') return;
    const menu = terminalMenu.closest('.menu-item');
    menu.classList.remove('open');
    menu.focus();
    const tab = activeTab();
    if (tab) void openFolderTool(tab, tab.path);
});
terminalMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    terminalMenu.click();
});
const dashboardMenu = document.querySelector('[data-action="go-dashboard"]');
dashboardMenu.addEventListener('click', event => {
    event.stopPropagation();
    dashboardMenu.closest('.menu-item').classList.remove('open');
    navigate(DASHBOARD_LOCATION);
});
dashboardMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    dashboardMenu.click();
});
const recentMenu = document.querySelector('[data-action="go-recent"]');
recentMenu.addEventListener('click', event => {
    event.stopPropagation();
    if (!recentSupported) return;
    recentMenu.closest('.menu-item').classList.remove('open');
    openRecent();
});
recentMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    recentMenu.click();
});
document.querySelector('[data-action="go-home"]').addEventListener('click', async () => {
    navigate(homePath || await invoke('home_directory'));
});
document.querySelector('[data-action="go-root"]').addEventListener('click', () => navigate(filesystemPath));
document.querySelector('[data-action="up"]').addEventListener('click', navigateUp);
document.querySelector('[data-action="back"]').addEventListener('click', () => navigateHistory(-1));
document.querySelector('[data-action="forward"]').addEventListener('click', () => navigateHistory(1));
const newWindowMenu = document.querySelector('[data-action="new-window"]');
newWindowMenu.addEventListener('click', event => {
    event.stopPropagation();
    const menu = newWindowMenu.closest('.menu-item');
    menu.classList.remove('open');
    menu.focus();
    const path = activeTab()?.path;
    if (homePath) void openNewWindow(validTabLocation(path) ? path : homePath);
});
newWindowMenu.addEventListener('keydown', event => {
    if (!['Enter', ' '].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    newWindowMenu.click();
});
document.querySelector('[data-action="new-tab"]').addEventListener('click', () => createTab(activeTab()?.path || homePath));
document.querySelector('[data-action="new-folder"]').addEventListener('click', createFolder);
document.querySelector('[data-action="rename"]').addEventListener('click', renameSelected);
propertiesButton.addEventListener('click', showProperties);
propertiesMenu.addEventListener('click', event => {
    event.stopPropagation();
    if (propertiesButton.disabled) return;
    const menu = propertiesMenu.closest('.menu-item');
    menu.classList.remove('open');
    showProperties();
});
openFolderInTabMenu.addEventListener('click', event => {
    event.stopPropagation();
    if (openFolderInTabMenu.getAttribute('aria-disabled') === 'true') return;
    const tab = activeTab();
    const [entry] = selectedSafeEntries(tab) || [];
    if (!entry?.isDirectory || !canActivateEntry(tab)) return;
    openFolderInTabMenu.closest('.menu-item').classList.remove('open');
    createTab(entry.path);
});
closeTabMenu.addEventListener('click', event => {
    event.stopPropagation();
    closeTabMenu.closest('.menu-item').classList.remove('open');
    closeTab(activeTabId);
});
for (const item of [propertiesMenu, openFolderInTabMenu, refreshMenu, closeTabMenu, sidebarMenu]) {
    item.addEventListener('keydown', event => {
        if (['Enter', ' '].includes(event.key)) {
            event.preventDefault();
            item.click();
        }
    });
}
document.querySelector('[data-action="cut"]').addEventListener('click', () => { if (!cutButton.disabled) copySelected('move'); });
document.querySelector('[data-action="copy"]').addEventListener('click', () => copySelected());
document.querySelector('[data-action="paste"]').addEventListener('click', pasteCopied);
document.querySelector('[data-action="select-all"]').addEventListener('click', selectAll);
document.querySelector('[data-action="view-grid"]').addEventListener('click', () => setViewMode('grid'));
document.querySelector('[data-action="view-list"]').addEventListener('click', () => setViewMode('list'));
document.querySelector('[data-action="group-none"]').addEventListener('click', () => setGroupMode('None'));
document.querySelector('[data-action="group-type"]').addEventListener('click', () => setGroupMode('Type'));
document.querySelector('[data-action="group-date"]').addEventListener('click', () => setGroupMode('Date Modified'));
document.querySelector('[data-action="group-size"]').addEventListener('click', () => setGroupMode('Size'));
sidebarMenu.addEventListener('click', event => {
    event.stopPropagation();
    const menu = sidebarMenu.closest('.menu-item');
    menu.classList.remove('open');
    menu.focus();
    setSidebarExpanded(!sidebarExpanded, true);
});
refreshMenu.addEventListener('click', event => {
    event.stopPropagation();
    const menu = event.currentTarget.closest('.menu-item');
    menu.classList.remove('open');
    menu.focus();
    void refreshDirectory();
});
function bindViewToggle(action, command, label) {
    const item = document.querySelector(`[data-action="${action}"]`);
    item.addEventListener('click', event => {
        event.stopPropagation();
        const menu = item.closest('.menu-item');
        menu.classList.remove('open');
        menu.focus();
        void invoke(command).catch(error => {
            showMessage(`Could not toggle ${label}: ${error?.message || String(error)}`, 'error');
        });
    });
    item.addEventListener('keydown', event => {
        if (!['Enter', ' '].includes(event.key)) return;
        event.preventDefault();
        event.stopPropagation();
        item.click();
    });
}
bindViewToggle('fullscreen', 'toggle_fullscreen', 'full screen');
bindViewToggle('toggle-devtools', 'toggle_devtools', 'developer tools');
document.querySelector('[data-action="reload"]').addEventListener('click', () => {
    const tab = activeTab();
    if (tab) tab.filter = '';
    saveSession();
    location.reload();
});
document.querySelector('[data-action="exit"]').addEventListener('click', closeAppWindow);

// Native modal dialogs keep focus and file shortcuts out of the view behind Help.
function showHelpDialog(id, trigger) {
    const dialog = document.getElementById(id);
    document.querySelectorAll('.menu-item.open').forEach(item => item.classList.remove('open'));
    dialog.showModal();
    dialog.querySelector('[data-dialog-close]').focus();
    dialog.addEventListener('close', () => trigger.focus(), { once: true });
}

for (const dialog of document.querySelectorAll('.tauri-help-dialog')) {
    dialog.querySelector('[data-dialog-close]').addEventListener('click', () => dialog.close());
    dialog.addEventListener('keydown', event => {
        event.stopPropagation();
        if (event.key === 'Tab') {
            if (event.ctrlKey) {
                event.preventDefault();
                return;
            }
            const focusable = [...dialog.querySelectorAll('a[href], button, [tabindex="0"]')];
            const first = focusable[0];
            const last = focusable[focusable.length - 1];
            if (event.shiftKey && document.activeElement === first) {
                event.preventDefault();
                last.focus();
            } else if (!event.shiftKey && document.activeElement === last) {
                event.preventDefault();
                first.focus();
            }
        } else if (event.key === 'F5' || ((event.ctrlKey || event.metaKey)
            && ['t', 'l', 'n', 'b', 'x', 'v', 'r', 'w'].includes(event.key.toLowerCase()))) {
            event.preventDefault();
        }
    });
}

const projectHomepageStatus = document.getElementById('project-homepage-status');
document.getElementById('project-homepage').addEventListener('click', async event => {
    event.preventDefault();
    projectHomepageStatus.textContent = '';
    try {
        await invoke('open_project_homepage');
    } catch (error) {
        projectHomepageStatus.textContent = `Could not open Project Homepage: ${error?.message || String(error)}`;
    }
});

for (const action of ['keyboard-shortcuts', 'about']) {
    const trigger = document.querySelector(`[data-action="${action}"]`);
    trigger.addEventListener('click', event => {
        event.stopPropagation();
        const menu = trigger.closest('.menu-item');
        showHelpDialog(action === 'about' ? 'about-dialog' : 'shortcuts-dialog', menu);
        if (action === 'about') {
            const version = document.getElementById('about-app-version');
            projectHomepageStatus.textContent = '';
            document.getElementById('about-app-name').textContent = 'SFM';
            version.textContent = 'Loading version…';
            version.classList.add('tauri-loading');
            document.getElementById('about-app-description').textContent = '';
            invoke('app_info').then(info => {
                document.getElementById('about-app-name').textContent = info.name;
                version.textContent = `Version ${info.version}`;
                document.getElementById('about-app-description').textContent = info.description;
            }).catch(() => {
                version.textContent = 'Version information unavailable';
            }).finally(() => version.classList.remove('tauri-loading'));
        }
    });
    trigger.addEventListener('keydown', event => {
        if (['Enter', ' '].includes(event.key)) {
            event.preventDefault();
            event.stopPropagation();
            trigger.click();
        }
    });
}

document.querySelectorAll('.menu-item').forEach(item => {
    item.addEventListener('keydown', event => {
        if (event.target === item && ['Enter', ' '].includes(event.key)) {
            event.preventDefault();
            item.click();
        }
    });
    item.addEventListener('click', event => {
        event.stopPropagation();
        document.querySelectorAll('.menu-item.open').forEach(open => open.classList.remove('open'));
        item.classList.add('open');
    });
});
document.addEventListener('click', event => {
    if (!event.target.closest('.titlebar')) {
        document.querySelectorAll('.menu-item.open').forEach(item => item.classList.remove('open'));
    }
});

updateViewControls();
start();
