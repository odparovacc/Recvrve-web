//! Scrollbars drawn over the content instead of beside it, everywhere in the app: the
//! champion and groups grids, the graph, the team panels, the tab strip, popups and menus.
//!
//! A native scrollbar takes room from its area: when it appeared (a hovered tile growing
//! past the bottom of the champion grid was enough), the area got narrower and re-wrapped
//! its content, which could make the scrollbar go and the content re-wrap back in a loop.
//! The app hides every native scrollbar (see style.css) and lays thin thumbs over the
//! right (and bottom) edge of whatever scrolls instead, shown only while there is
//! something to scroll. They take no room, so they never move anything. The wheel and
//! touchpads scroll as usual; the thumbs can be dragged.
//!
//! Scrolling areas are found by themselves (anything whose content overflows an
//! `overflow: auto` or `scroll` box), so new panels get thumbs without being listed. The
//! thumbs live directly in `<body>`, outside what the app draws, follow their area on
//! screen, are clipped to the parts of it that are visible, and sit just above the popup
//! or panel the area is in.

use dioxus::prelude::*;

const SCRIPT: &str = r#"
(function () {
    if (window.__recvrveOverlayScroll) return;
    window.__recvrveOverlayScroll = true;
    const MIN_THUMB = 24;
    const WIDTH = 6;          // the thumb's thickness
    const EDGE = 8;           // from the area's inner edge to the thumb's outer side
    // area -> { y, x: thumb elements or null, clips: clipping ancestors, z }
    const areas = new Map();
    function scrolls(value) {
        return value === 'auto' || value === 'scroll' || value === 'overlay';
    }
    function color() {
        const app = document.querySelector('.app');
        const muted = app && getComputedStyle(app).getPropertyValue('--muted').trim();
        return muted || '#8a90a3';
    }
    // What `el` lets scroll, if anything: { y, x } booleans.
    function overflow(el) {
        const y = el.scrollHeight > el.clientHeight + 1 && el.clientHeight > 0;
        const x = el.scrollWidth > el.clientWidth + 1 && el.clientWidth > 0;
        if (!y && !x) return null;
        const cs = getComputedStyle(el);
        const sy = y && scrolls(cs.overflowY), sx = x && scrolls(cs.overflowX);
        return sy || sx ? { y: sy, x: sx } : null;
    }
    // The ancestors that clip `el` (their overflow isn't visible), and the stacking level
    // its thumbs need: just above the highest stacked box it is in.
    function context(el) {
        const clips = [];
        let z = 4;
        for (let a = el.parentElement; a && a !== document.documentElement; a = a.parentElement) {
            const cs = getComputedStyle(a);
            if (cs.overflowX !== 'visible' || cs.overflowY !== 'visible') clips.push(a);
            const zi = parseInt(cs.zIndex, 10);
            if (!isNaN(zi) && zi > z) z = zi;
        }
        return { clips, z: z + 1 };
    }
    function makeThumb(el, axis) {
        const thumb = document.createElement('div');
        thumb.className = 'overlay-thumb ' + (axis === 'y' ? 'vertical' : 'horizontal');
        thumb.addEventListener('pointerdown', (e) => {
            e.preventDefault();
            e.stopPropagation();
            thumb.setPointerCapture(e.pointerId);
            thumb.classList.add('dragging');
            const y = axis === 'y';
            const start = y ? e.clientY : e.clientX;
            const startPos = y ? el.scrollTop : el.scrollLeft;
            const total = y ? el.scrollHeight : el.scrollWidth;
            const view = y ? el.clientHeight : el.clientWidth;
            const len = Math.max(MIN_THUMB, view * view / total);
            const move = (m) => {
                const d = ((y ? m.clientY : m.clientX) - start) * (total - view) / Math.max(1, view - len);
                if (y) el.scrollTop = startPos + d; else el.scrollLeft = startPos + d;
            };
            const up = () => {
                thumb.classList.remove('dragging');
                thumb.removeEventListener('pointermove', move);
                thumb.removeEventListener('pointerup', up);
                thumb.removeEventListener('pointercancel', up);
            };
            thumb.addEventListener('pointermove', move);
            thumb.addEventListener('pointerup', up);
            thumb.addEventListener('pointercancel', up);
        });
        document.body.appendChild(thumb);
        return thumb;
    }
    // The part of `el` on screen: its box cut by every clipping ancestor.
    function visible(el, clips) {
        const r = el.getBoundingClientRect();
        let top = r.top, bottom = r.bottom, left = r.left, right = r.right;
        for (const a of clips) {
            const c = a.getBoundingClientRect();
            top = Math.max(top, c.top); bottom = Math.min(bottom, c.bottom);
            left = Math.max(left, c.left); right = Math.min(right, c.right);
        }
        return { r, top, bottom, left, right };
    }
    function hide(thumb) { if (thumb) thumb.style.display = 'none'; }
    function show(thumb, left, top, width, height, v, z) {
        // Cut to the visible part of the area.
        const t = Math.max(top, v.top), b = Math.min(top + height, v.bottom);
        const l = Math.max(left, v.left), r = Math.min(left + width, v.right);
        if (b - t < 4 || r - l < 4) { hide(thumb); return; }
        const s = thumb.style;
        s.display = 'block';
        s.left = l + 'px'; s.top = t + 'px'; s.width = (r - l) + 'px'; s.height = (b - t) + 'px';
        s.zIndex = z;
    }
    function place(el, a) {
        if (!el.isConnected) { hide(a.y); hide(a.x); return; }
        const v = visible(el, a.clips);
        const r = v.r;
        if (a.y) {
            const view = el.clientHeight, total = el.scrollHeight;
            if (total > view + 1 && view > 0) {
                const len = Math.max(MIN_THUMB, view * view / total);
                const top = r.top + el.clientTop + (view - len) * el.scrollTop / (total - view);
                show(a.y, r.left + el.clientLeft + el.clientWidth - EDGE, top, WIDTH, len, v, a.z);
            } else hide(a.y);
        }
        if (a.x) {
            const view = el.clientWidth, total = el.scrollWidth;
            if (total > view + 1 && view > 0) {
                const len = Math.max(MIN_THUMB, view * view / total);
                const left = r.left + el.clientLeft + (view - len) * el.scrollLeft / (total - view);
                show(a.x, left, r.top + el.clientTop + el.clientHeight - EDGE, len, WIDTH, v, a.z);
            } else hide(a.x);
        }
    }
    function track(el, o) {
        let a = areas.get(el);
        if (!a) {
            a = { y: null, x: null, ...context(el) };
            areas.set(el, a);
        }
        if (o.y && !a.y) a.y = makeThumb(el, 'y');
        if (o.x && !a.x) a.x = makeThumb(el, 'x');
        place(el, a);
    }
    function forget(el, a) {
        if (a.y) a.y.remove();
        if (a.x) a.x.remove();
        areas.delete(el);
    }
    function placeAll() {
        for (const [el, a] of areas) place(el, a);
    }
    // Looks through the whole page for areas that scroll. Most elements don't overflow, so
    // only those that do are styled-checked.
    function scan() {
        const c = color();
        document.documentElement.style.setProperty('--thumb', c);
        for (const [el, a] of areas) {
            if (!el.isConnected || !overflow(el)) forget(el, a);
        }
        for (const el of document.body.querySelectorAll('*')) {
            if (el.classList.contains('overlay-thumb')) continue;
            const o = overflow(el);
            if (o) track(el, o);
        }
    }
    // The areas a hovered element is in (a tile growing on hover can make one overflow).
    function checkAncestors(el) {
        for (let a = el; a && a !== document.body; a = a.parentElement) {
            const o = overflow(a);
            if (o) track(a, o);
        }
    }
    let scanScheduled = false;
    function scheduleScan() {
        if (scanScheduled) return;
        scanScheduled = true;
        setTimeout(() => requestAnimationFrame(() => { scanScheduled = false; scan(); }), 120);
    }
    let placeScheduled = false;
    function schedulePlace() {
        if (placeScheduled) return;
        placeScheduled = true;
        requestAnimationFrame(() => { placeScheduled = false; placeAll(); });
    }
    // Any scroll can move other areas on screen (an area inside a scrolling column).
    document.addEventListener('scroll', schedulePlace, true);
    window.addEventListener('resize', () => { schedulePlace(); scheduleScan(); });
    // Elements added or removed (search, filters, panels, popups). Only those are watched,
    // so the thumbs' own style changes never set this off again.
    new MutationObserver((records) => {
        if (records.some(r => !(r.target.classList && r.target === document.body
            && [...r.addedNodes, ...r.removedNodes].every(n => n.classList && n.classList.contains('overlay-thumb'))))) {
            scheduleScan();
        }
    }).observe(document.body, { childList: true, subtree: true });
    document.addEventListener('pointerover', (e) => {
        if (e.target instanceof Element && !e.target.classList.contains('overlay-thumb')) {
            requestAnimationFrame(() => { checkAncestors(e.target); placeAll(); });
        }
    }, true);
    document.addEventListener('transitionend', schedulePlace, true);
    setInterval(scan, 1000);
    scan();
})();
"#;

/// Installs the overlay scrollbars (once; later calls do nothing).
pub fn install() {
    let _ = document::eval(SCRIPT);
}
