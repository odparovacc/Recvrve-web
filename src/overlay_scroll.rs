//! Scrollbars drawn over the champion and groups grids instead of beside them.
//!
//! A native scrollbar takes room from its grid: when it appeared (a hovered tile growing
//! past the bottom was enough), the grid got narrower and re-wrapped its tiles, which could
//! make the scrollbar go and the tiles re-wrap back in a loop. These grids hide their
//! native scrollbar (see `.grid` in style.css) and get a thin thumb laid over their right
//! edge instead, shown only while there is something to scroll. It takes no room, so it
//! never moves a tile. The wheel and touchpads scroll as usual; the thumb can be dragged.
//!
//! The thumbs live directly in `<body>`, outside what the app draws, and follow their
//! grid's position on screen.

use dioxus::prelude::*;

const SCRIPT: &str = r#"
(function () {
    if (window.__recvrveOverlayScroll) return;
    window.__recvrveOverlayScroll = true;
    const SELECTOR = '.grid, .groups-panel > .group-grid';
    const MIN_THUMB = 24;
    const bars = new Map(); // grid -> thumb
    function color() {
        const app = document.querySelector('.app');
        const muted = app && getComputedStyle(app).getPropertyValue('--muted').trim();
        return muted || '#8a90a3';
    }
    function geometry(el) {
        const sh = el.scrollHeight, ch = el.clientHeight;
        if (ch === 0 || sh <= ch + 1) return null;
        const h = Math.max(MIN_THUMB, ch * ch / sh);
        return { sh, ch, h };
    }
    function place(el, thumb) {
        const g = geometry(el);
        const r = el.getBoundingClientRect();
        if (!g || r.width === 0) {
            thumb.style.display = 'none';
            return;
        }
        const top = r.top + (g.ch - g.h) * el.scrollTop / (g.sh - g.ch);
        thumb.style.display = 'block';
        thumb.style.left = (r.right - 8) + 'px';
        thumb.style.top = top + 'px';
        thumb.style.height = g.h + 'px';
    }
    function make(el) {
        const thumb = document.createElement('div');
        thumb.className = 'overlay-thumb';
        thumb.style.setProperty('--thumb', color());
        thumb.addEventListener('pointerdown', (e) => {
            const g = geometry(el);
            if (!g) return;
            e.preventDefault();
            thumb.setPointerCapture(e.pointerId);
            thumb.classList.add('dragging');
            const startY = e.clientY, startTop = el.scrollTop;
            const move = (m) => {
                el.scrollTop = startTop + (m.clientY - startY) * (g.sh - g.ch) / (g.ch - g.h);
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
    // Grids come and go with the panels, tabs and filters: keep one thumb per grid shown.
    function update() {
        const grids = new Set(document.querySelectorAll(SELECTOR));
        const c = color();
        for (const [el, thumb] of bars) {
            if (!grids.has(el) || !el.isConnected) {
                thumb.remove();
                bars.delete(el);
            }
        }
        for (const el of grids) {
            let thumb = bars.get(el);
            if (!thumb) {
                thumb = make(el);
                bars.set(el, thumb);
            }
            thumb.style.setProperty('--thumb', c);
            place(el, thumb);
        }
    }
    document.addEventListener('scroll', (e) => {
        const thumb = bars.get(e.target);
        if (thumb) place(e.target, thumb);
        // The middle column itself can scroll, moving the grids on screen.
        else for (const [el, t] of bars) place(el, t);
    }, true);
    // At most one update per frame.
    let scheduled = false;
    function schedule() {
        if (scheduled) return;
        scheduled = true;
        requestAnimationFrame(() => {
            scheduled = false;
            update();
        });
    }
    window.addEventListener('resize', schedule);
    // Tiles appearing or going (search, filters, panels) and tiles growing on hover change
    // what there is to scroll. Only added and removed elements are watched, so the thumbs'
    // own style changes never set this off again.
    new MutationObserver(schedule).observe(document.body, { childList: true, subtree: true });
    document.addEventListener('pointerover', schedule, true);
    document.addEventListener('transitionend', schedule, true);
    setInterval(update, 500);
    update();
})();
"#;

/// Installs the overlay scrollbars (once; later calls do nothing).
pub fn install() {
    let _ = document::eval(SCRIPT);
}
