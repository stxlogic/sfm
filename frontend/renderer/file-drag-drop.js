// Native title popups can cover the Copy/Move preview even under pointer capture.
function suppressDragTooltips(node, titles) {
    for (let element = node; element; element = element.parentElement) {
        const title = element.getAttribute('title');
        if (!title) continue;
        titles.set(element, title);
        element.removeAttribute('title');
    }
}

function restoreDragTooltips(titles) {
    for (const [element, title] of titles) {
        if (!element.hasAttribute('title')) element.setAttribute('title', title);
    }
    titles.clear();
}

/* Pointer events keep the Copy modifier available on Wayland during an internal drag. */
function installFileDragDrop({ viewport, startDrag, resolveTarget, drop, dragOutside }) {
    const threshold = 5;
    const canDragOutside = /^(Linux|Win)/.test(navigator.platform);
    let gesture = null;
    let suppressClick = false;
    function updateTarget(event) {
        const mode = event.ctrlKey || event.metaKey ? 'copy' : 'move';
        const node = document.elementFromPoint(gesture.x, gesture.y);
        suppressDragTooltips(node, gesture.titles);
        const target = resolveTarget(node, gesture.payload, mode);
        if (gesture.target?.element !== target?.element) {
            gesture.target?.element.classList.remove('tauri-drop-target');
            target?.element.classList.add('tauri-drop-target');
        }
        gesture.target = target;
        gesture.mode = mode;
        const { entries } = gesture.payload;
        gesture.modeLabel.textContent = target?.action === 'workspace' ? 'Add ' : mode === 'copy' ? 'Copy ' : 'Move ';
        gesture.nameLabel.textContent = entries.length === 1 ? entries[0].name : `${entries.length} items`;
        gesture.ghost.classList.toggle('tauri-drag-copy', mode === 'copy' && target?.action !== 'workspace');
        gesture.ghost.classList.toggle('tauri-drop-denied', !target);
        const bounds = gesture.ghost.getBoundingClientRect();
        gesture.ghost.style.left = `${Math.max(0, Math.min(gesture.x + 12, innerWidth - bounds.width))}px`;
        gesture.ghost.style.top = `${Math.max(0, Math.min(gesture.y + 12, innerHeight - bounds.height))}px`;
    }

    function finish() {
        const state = gesture;
        gesture = null;
        if (!state?.ghost) return;
        suppressClick = true;
        state.target?.element.classList.remove('tauri-drop-target');
        state.ghost.remove();
        restoreDragTooltips(state.titles);
        viewport.classList.remove('tauri-file-dragging');
        if (viewport.hasPointerCapture(state.pointerId)) viewport.releasePointerCapture(state.pointerId);
    }

    document.addEventListener('pointerdown', () => { suppressClick = false; }, true);
    viewport.addEventListener('pointerdown', event => {
        const card = event.target.closest('.tauri-entry');
        if (!card || gesture || event.button !== 0 || !event.isPrimary || event.pointerType === 'touch') return;
        gesture = { card, pointerId: event.pointerId, startX: event.clientX, startY: event.clientY };
    });
    viewport.addEventListener('dragstart', event => {
        if (event.target.closest('.tauri-entry')) event.preventDefault();
    });

    window.addEventListener('pointermove', event => {
        if (gesture?.pointerId !== event.pointerId) return;
        if (!(event.buttons & 1)) { finish(); return; }
        gesture.x = event.clientX;
        gesture.y = event.clientY;
        if (!gesture.payload) {
            if (Math.hypot(gesture.x - gesture.startX, gesture.y - gesture.startY) < threshold) return;
            const payload = startDrag(gesture.card);
            if (!payload) { finish(); return; }
            gesture.payload = payload;
        }
        if (canDragOutside && (gesture.x < 0 || gesture.y < 0 || gesture.x >= innerWidth || gesture.y >= innerHeight)) {
            const { entries } = gesture.payload;
            finish();
            suppressClick = true;
            dragOutside(entries);
            return;
        }
        if (!gesture.ghost) {
            gesture.titles = new Map();
            suppressDragTooltips(gesture.card, gesture.titles);
            gesture.ghost = document.createElement('div');
            gesture.ghost.className = 'tauri-file-drag-ghost';
            const list = gesture.card.closest('.list_view')?.closest('.tauri-directory');
            if (list) {
                const style = getComputedStyle(list);
                gesture.ghost.style.setProperty('--grid3-columns', style.getPropertyValue('--grid3-columns'));
                const { paddingLeft, paddingRight } = style;
                const width = viewport.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight);
                gesture.ghost.style.width = `calc(((${width}px + var(--grid3-gap)) / var(--grid3-columns) - var(--grid3-gap)) * var(--grid-card-scale))`;
            } else {
                gesture.ghost.style.width = `${gesture.card.getBoundingClientRect().width}px`;
            }
            gesture.ghost.setAttribute('aria-hidden', 'true');
            const icon = gesture.card.querySelector('.tauri-entry-icon')?.cloneNode(true);
            if (icon) gesture.ghost.append(icon);
            gesture.modeLabel = document.createElement('span');
            gesture.modeLabel.className = 'tauri-file-drag-mode';
            gesture.nameLabel = document.createElement('span');
            gesture.nameLabel.className = 'tauri-file-drag-name';
            gesture.ghost.append(gesture.modeLabel, gesture.nameLabel);
            document.body.append(gesture.ghost);
            viewport.classList.add('tauri-file-dragging');
            viewport.setPointerCapture(event.pointerId);
        }
        event.preventDefault();
        updateTarget(event);
    });

    window.addEventListener('pointerup', event => {
        if (gesture?.pointerId !== event.pointerId) return;
        const state = gesture;
        if (state.ghost) {
            state.x = event.clientX;
            state.y = event.clientY;
            updateTarget(event);
        }
        finish();
        if (state.target) drop(state.payload, state.target.path, state.mode, state.target);
    });
    window.addEventListener('pointercancel', event => {
        if (gesture?.pointerId === event.pointerId) finish();
    });
    viewport.addEventListener('lostpointercapture', event => {
        if (gesture?.pointerId === event.pointerId) finish();
    });
    window.addEventListener('blur', finish);
    document.addEventListener('keydown', event => {
        if (!gesture) return;
        if (event.key === 'Escape') {
            if (gesture.ghost) {
                event.preventDefault();
                event.stopImmediatePropagation();
            }
            finish();
        } else if (gesture.ghost && (event.key === 'Control' || event.key === 'Meta')) {
            updateTarget(event);
        }
    }, true);
    document.addEventListener('keyup', event => {
        if (gesture?.ghost && (event.key === 'Control' || event.key === 'Meta')) updateTarget(event);
    }, true);
    document.addEventListener('click', event => {
        if (!suppressClick || !event.detail) return;
        suppressClick = false;
        event.preventDefault();
        event.stopImmediatePropagation();
    }, true);
}

function watchExternalFileDrops({ listen, getPayload, resolveTarget, drop }) {
    const titles = new Map();
    let entries = [];
    let highlight = null;

    return listen(event => {
        if (event.type === 'enter' || event.type === 'drop') {
            const paths = Array.isArray(event.paths) && event.paths.length <= 100_000 ? event.paths : [];
            entries = [...new Set(paths.filter(validSessionPath))].map(path => ({ path, isDirectory: true }));
        }

        let target = null;
        const payload = entries.length ? getPayload(entries) : null;
        if (payload && event.position) {
            const { x, y } = event.position;
            // Wry forwards GTK widget coordinates directly on Linux.
            const scale = navigator.platform.startsWith('Linux') ? 1 : window.devicePixelRatio;
            const hit = document.elementFromPoint(x / scale, y / scale);
            suppressDragTooltips(hit, titles);
            target = resolveTarget(hit, payload, 'copy');
        }

        const ended = event.type === 'drop' || event.type === 'leave';
        if (ended || highlight !== target?.element) {
            highlight?.classList.remove('tauri-drop-target');
            highlight = ended ? null : target?.element;
            highlight?.classList.add('tauri-drop-target');
        }
        if (ended) {
            restoreDragTooltips(titles);
            entries = [];
        }
        if (event.type === 'drop' && target) drop(payload, target.path, 'copy', target);
    });
}
