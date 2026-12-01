/* Loaded before tauri-app.js so the packaged page and file-based renderer tests can share it. */
function installDragSelection({ viewport, rectangle, activeTab, virtualView, updateSelection, clearSelection }) {
    const background = '.main, .tauri-directory, .tauri-group, .tauri-group-items, .tauri-virtual-rows';
    const threshold = 4;
    const scrollZone = 60;
    const maxScroll = 15;
    let gesture = null;
    let frame = 0;
    let suppressClick = false;

    const additive = event => event.ctrlKey || event.metaKey;
    const clamp = (value, min, max) => Math.max(min, Math.min(value, max));
    const sameView = ({ tab, requestId, listing }) => activeTab() === tab && tab.status === 'ready'
        && tab.requestId === requestId && viewport.firstElementChild === listing;

    function viewportBounds() {
        const { left, top } = viewport.getBoundingClientRect();
        const header = viewport.querySelector('.tauri-list-header');
        return {
            left,
            top: Math.max(top, header?.getBoundingClientRect().bottom ?? top),
            right: left + viewport.clientWidth,
            bottom: top + viewport.clientHeight
        };
    }

    function hits(area) {
        const picked = new Set();
        const view = virtualView();
        if (!view) {
            for (const card of viewport.querySelectorAll('.tauri-entry')) {
                const { left, right, top, bottom } = card.getBoundingClientRect();
                if (left < area.right && right > area.left && top < area.bottom && bottom > area.top) {
                    picked.add(card.dataset.path);
                }
            }
            return picked;
        }

        // Virtual cards have uniform row geometry and may be unmounted during autoscroll.
        const { sections, columns, entries, grid, gap, stride, rowHeight } = view;
        const sample = view.cards.values().next().value;
        const style = sample && getComputedStyle(sample);
        const marginLeft = parseFloat(style?.marginLeft) || 0;
        const marginTop = parseFloat(style?.marginTop) || 0;
        for (const section of sections) {
            const bounds = section.rows.getBoundingClientRect();
            const top = bounds.top + marginTop;
            const first = Math.max(0, Math.floor((area.top - top) / stride));
            const last = Math.min(section.rowCount, Math.ceil((area.bottom - top) / stride));
            const columnWidth = (bounds.width + gap) / columns;
            const cardWidth = grid ? 0.95 * (columnWidth - gap) : bounds.width;
            for (let row = first; row < last; row++) {
                const y = top + row * stride;
                if (y + rowHeight <= area.top) continue;
                for (let column = 0; column < columns; column++) {
                    const index = section.start + row * columns + column;
                    if (index >= section.end) break;
                    const left = bounds.left + marginLeft + column * columnWidth;
                    if (left < area.right && left + cardWidth > area.left) picked.add(entries[index].path);
                }
            }
        }
        return picked;
    }

    function apply(state, selection, anchor) {
        const { tab } = state;
        if (tab.selectionAnchor === anchor && selection.size === tab.selected.size
            && [...selection].every(path => tab.selected.has(path))) return;
        tab.selected = selection;
        tab.selectionAnchor = anchor;
        updateSelection(tab);
    }

    function paint(bounds) {
        const state = gesture;
        const x = clamp(state.x, bounds.left, bounds.right);
        const y = clamp(state.y, bounds.top, bounds.bottom);
        const startX = state.startX - viewport.scrollLeft;
        const startY = state.startY - viewport.scrollTop;
        const area = {
            left: Math.min(startX, x), right: Math.max(startX, x),
            top: Math.min(startY, y), bottom: Math.max(startY, y)
        };
        const left = Math.max(bounds.left, area.left);
        const right = Math.min(bounds.right, area.right);
        const top = Math.max(bounds.top, area.top);
        const bottom = Math.min(bounds.bottom, area.bottom);
        Object.assign(rectangle.style, {
            left: `${left}px`, top: `${top}px`,
            width: `${right - left}px`, height: `${bottom - top}px`
        });
        const selection = hits(area);
        if (state.additive) for (const path of state.original) selection.add(path);
        const anchor = state.additive && selection.has(state.anchor) ? state.anchor : selection.values().next().value ?? null;
        apply(state, selection, anchor);
    }

    function update() {
        frame = 0;
        if (!gesture?.dragging) return;
        if (!sameView(gesture)) { finish(false); return; }
        const bounds = viewportBounds();
        const zone = Math.min(scrollZone, (bounds.bottom - bounds.top) / 2);
        const fromTop = gesture.y - bounds.top;
        const fromBottom = bounds.bottom - gesture.y;
        let speed = 0;
        if (zone > 0 && fromTop < zone) speed = -maxScroll * (1 - Math.max(0, fromTop) / zone);
        else if (zone > 0 && fromBottom < zone) speed = maxScroll * (1 - Math.max(0, fromBottom) / zone);
        const previous = viewport.scrollTop;
        if (speed) viewport.scrollBy({ top: speed, behavior: 'instant' });
        paint(bounds);
        if (viewport.scrollTop !== previous) scheduleUpdate();
    }

    function scheduleUpdate() {
        if (gesture?.dragging && !frame) frame = requestAnimationFrame(update);
    }

    function finish(commit) {
        const state = gesture;
        if (!state) return;
        if (frame) cancelAnimationFrame(frame);
        frame = 0;
        if (state.dragging && sameView(state)) {
            if (commit) paint(viewportBounds());
            else apply(state, state.original, state.anchor);
        }
        gesture = null;
        rectangle.hidden = true;
        viewport.classList.remove('tauri-drag-selecting');
        if (viewport.hasPointerCapture(state.pointerId)) viewport.releasePointerCapture(state.pointerId);
        if (state.dragging) suppressClick = true;
    }

    document.addEventListener('pointerdown', () => { suppressClick = false; }, true);
    viewport.addEventListener('pointerdown', event => {
        const tab = activeTab();
        if (gesture || event.button !== 0 || !event.isPrimary || event.pointerType === 'touch'
            || tab?.status !== 'ready' || !event.target.matches(background)) return;
        const bounds = viewportBounds();
        if (event.clientX >= bounds.right || event.clientY >= bounds.bottom || event.clientY < bounds.top) return;
        gesture = {
            tab, requestId: tab.requestId, listing: viewport.firstElementChild, pointerId: event.pointerId,
            x: event.clientX, y: event.clientY, initialX: event.clientX, initialY: event.clientY,
            startX: event.clientX + viewport.scrollLeft, startY: event.clientY + viewport.scrollTop,
            original: new Set(tab.selected), anchor: tab.selectionAnchor, additive: additive(event), dragging: false
        };
        viewport.classList.add('tauri-drag-selecting');
    });

    window.addEventListener('pointermove', event => {
        if (gesture?.pointerId !== event.pointerId) return;
        if (!(event.buttons & 1)) { finish(true); return; }
        if (!sameView(gesture)) { finish(false); return; }
        gesture.x = event.clientX;
        gesture.y = event.clientY;
        gesture.additive = additive(event);
        if (!gesture.dragging) {
            if (Math.hypot(gesture.x - gesture.initialX, gesture.y - gesture.initialY) < threshold) return;
            gesture.dragging = true;
            viewport.setPointerCapture(event.pointerId);
            rectangle.hidden = false;
        }
        event.preventDefault();
        scheduleUpdate();
    });

    window.addEventListener('pointerup', event => {
        if (gesture?.pointerId !== event.pointerId) return;
        gesture.x = event.clientX;
        gesture.y = event.clientY;
        gesture.additive = additive(event);
        finish(true);
    });
    viewport.addEventListener('lostpointercapture', event => {
        if (gesture?.pointerId === event.pointerId) finish(false);
    });
    window.addEventListener('pointercancel', event => {
        if (gesture?.pointerId === event.pointerId) finish(false);
    });
    window.addEventListener('blur', () => finish(false));
    viewport.addEventListener('selectstart', event => {
        if (gesture) event.preventDefault();
    });
    viewport.addEventListener('scroll', scheduleUpdate, { passive: true });
    document.addEventListener('keydown', event => {
        if (event.key !== 'Escape' || !gesture?.dragging) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        finish(false);
    }, true);

    viewport.addEventListener('click', event => {
        if (suppressClick && event.detail) {
            suppressClick = false;
            event.preventDefault();
            event.stopImmediatePropagation();
            return;
        }
        if (event.target.matches(background) && !additive(event) && !event.shiftKey && !event.altKey) {
            clearSelection();
        }
    }, true);
}
