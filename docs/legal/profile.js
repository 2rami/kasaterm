// Port of the WhoAmI deck navigation. The KASA site renders the slides as static HTML.
const root = document.querySelector('.whoami-root');
const deck = root.querySelector('.deck');
const track = deck.querySelector('.track');
const slides = Array.from(track.children);
const dots = Array.from(root.querySelectorAll('.navdots button'));
const progress = root.querySelector('.deck-progress');
const counter = root.querySelector('.counter');
const previous = root.querySelector('[data-prev]');
const next = root.querySelector('[data-next]');
const theme = root.querySelector('[data-theme]');
const themeLabel = theme.querySelector('[data-theme-label]');
let active = 0;

function setTheme(light) {
    root.dataset.wa = light ? 'light' : 'dark';
    themeLabel.textContent = light ? 'dark' : 'light';
    theme.querySelector('[data-sun]').hidden = light;
    theme.querySelector('[data-moon]').hidden = !light;
}

function go(index, updateHash = true) {
    const old = slides[active];
    active = Math.max(0, Math.min(slides.length - 1, index));
    const current = slides[active];
    const moveFocus = old !== current && old.contains(document.activeElement);

    track.style.transform = `translateX(-${active * 100}%)`;
    progress.style.width = `${((active + 1) / slides.length) * 100}%`;
    counter.textContent = `${String(active + 1).padStart(2, '0')} / ${String(slides.length).padStart(2, '0')}`;
    previous.disabled = active === 0;
    next.disabled = active === slides.length - 1;
    slides.forEach((slide, position) => {
        slide.classList.toggle('active', position === active);
        slide.inert = position !== active;
    });
    dots.forEach((dot, position) => {
        dot.classList.toggle('active', position === active);
        if (position === active) dot.setAttribute('aria-current', 'location');
        else dot.removeAttribute('aria-current');
    });
    if (moveFocus) current.querySelector('h1, h2').focus({preventScroll: true});
    if (updateHash && location.hash !== `#${current.id}`) {
        history.replaceState(null, '', `#${current.id}`);
    }
}

function goToHash() {
    const index = slides.findIndex(slide => `#${slide.id}` === location.hash);
    if (index >= 0 || !location.hash) go(Math.max(0, index), false);
}

setTheme(window.matchMedia('(prefers-color-scheme: light)').matches);
root.classList.add('has-deck');
root.querySelectorAll('.navdots, .deck-nav, [data-theme]').forEach(control => { control.hidden = false; });
const initialSlide = slides.findIndex(slide => `#${slide.id}` === location.hash);
go(Math.max(0, initialSlide), false);
window.addEventListener('hashchange', goToHash);
theme.addEventListener('click', () => setTheme(root.dataset.wa === 'dark'));

root.querySelectorAll('[data-go]').forEach(control => {
    control.addEventListener('click', event => {
        event.preventDefault();
        go(Number(control.dataset.go));
    });
});
previous.addEventListener('click', () => go(active - 1));
next.addEventListener('click', () => go(active + 1));

window.addEventListener('keydown', event => {
    if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    const target = event.target instanceof Element ? event.target : document.activeElement;
    if (target?.closest('input, textarea, select, [contenteditable]')) return;
    if (event.key === ' ' && target?.closest('a, button')) return;
    const current = slides[active];
    const scrolling = current.scrollHeight > current.clientHeight + 2;
    const atTop = current.scrollTop <= 1;
    const atBottom = current.scrollTop + current.clientHeight >= current.scrollHeight - 2;
    const forward = ['ArrowRight', 'ArrowDown', 'PageDown', ' '].includes(event.key);
    const backward = ['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace'].includes(event.key);
    if (scrolling && ((forward && event.key !== 'ArrowRight' && !atBottom) ||
        (backward && event.key !== 'ArrowLeft' && !atTop))) return;
    if (forward) go(active + 1);
    else if (backward) go(active - 1);
    else if (event.key === 'Home') go(0);
    else if (event.key === 'End') go(slides.length - 1);
    else if (/^[1-9]$/.test(event.key) && Number(event.key) <= slides.length) go(Number(event.key) - 1);
    else return;
    event.preventDefault();
});

deck.addEventListener('click', event => {
    if (event.target.closest('a, button') || String(window.getSelection())) return;
    if (active < slides.length - 1) go(active + 1);
});

let touchStart = null;
deck.addEventListener('touchstart', event => {
    const point = event.touches[0];
    touchStart = event.touches.length === 1 ? [point.clientX, point.clientY] : null;
}, {passive: true});
deck.addEventListener('touchend', event => {
    if (!touchStart) return;
    const point = event.changedTouches[0];
    const dx = point.clientX - touchStart[0];
    const dy = point.clientY - touchStart[1];
    touchStart = null;
    if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.4) go(active + (dx < 0 ? 1 : -1));
}, {passive: true});
