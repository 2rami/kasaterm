const hero = document.querySelector('.hr');
const apps = document.querySelector('.ap');
const rows = [...apps.querySelectorAll('.ap-row')];
const menu = document.querySelector('.top-nav');
let frame = 0;

function paint() {
    frame = 0;
    const progress = Math.min(1, Math.max(0, scrollY / Math.max(1, hero.offsetHeight)));
    document.body.style.setProperty('--p', progress.toFixed(4));
    document.body.toggleAttribute('data-past', scrollY > hero.offsetHeight - 40);
}

function select(row) {
    for (const item of rows) item.toggleAttribute('data-on', item === row);
    document.body.style.setProperty('--tint-now', row.style.getPropertyValue('--tint'));
}

addEventListener('scroll', () => { if (!frame) frame = requestAnimationFrame(paint); }, { passive: true });
paint();

// The row crossing the middle of the viewport is the one being read.
const watcher = new IntersectionObserver((entries) => {
    for (const entry of entries) if (entry.isIntersecting) select(entry.target);
}, { rootMargin: '-48% 0px -48% 0px' });
for (const row of rows) {
    watcher.observe(row);
    row.addEventListener('pointerenter', () => select(row));
    row.addEventListener('focusin', () => select(row));
}
select(rows[0]);

// The silent loop only plays while on screen; the button swaps in the full film with sound.
const film = document.querySelector('.fm-video');
const watch = document.querySelector('.fm-play');
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches || navigator.connection?.saveData;
let fullFilm = false;
if (!calm) {
    new IntersectionObserver(([entry]) => {
        if (fullFilm) return;
        if (entry.isIntersecting) film.play().catch(() => {});
        else film.pause();
    }, { threshold: 0.35 }).observe(film);
}
watch.addEventListener('click', (event) => {
    event.preventDefault();
    fullFilm = true;
    film.loop = false;
    film.muted = false;
    film.controls = true;
    film.src = watch.getAttribute('href');
    film.play().catch(() => {});
    watch.hidden = true;
});

document.addEventListener('click', (event) => {
    if (menu.open && !menu.contains(event.target)) menu.open = false;
});
