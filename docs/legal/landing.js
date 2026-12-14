// The root site's Opening and Words scenes adapted to native scrolling.
const landing = document.body;
const opening = document.querySelector('.op');
const openingFrame = opening.querySelector('.op-frame');
const openingCard = opening.querySelector('.op-card');
const ka = opening.querySelector('.op-ka');
const sa = opening.querySelector('.op-sa');
const apps = document.querySelector('.wd');
const appFrame = apps.querySelector('.wd-frame');
const wordList = apps.querySelector('.wd-list');
const words = [...wordList.querySelectorAll('.wd-item')];
const tints = ['#E6F2FB', '#EEEAFB', '#FDEFE2'];
const clamp = (n) => Math.max(0, Math.min(1, n));
const lerp = (from, to, amount) => from + (to - from) * amount;
const reduce = matchMedia('(prefers-reduced-motion: reduce)');
const narrow = matchMedia('(max-width: 720px)');
const menu = document.querySelector('.top-nav');

let selected = -1;
let frameId = 0;

function progress(section, frame) {
    return clamp(-section.getBoundingClientRect().top / Math.max(1, section.offsetHeight - frame.offsetHeight));
}

function update() {
    frameId = 0;
    const open = progress(opening, openingFrame);
    const viewport = openingFrame.clientHeight;
    const mobile = narrow.matches;
    const movement = clamp((open - .05) / .7);
    const expand = movement < .5 ? 2 * movement ** 2 : 1 - (-2 * movement + 2) ** 2 / 2;
    const cardWidth = openingCard.offsetWidth;
    const scale = lerp(mobile ? .87 : Math.min(innerWidth * .4, 620) / cardWidth, 1, expand);
    const initialHeight = mobile ? cardWidth * 2 / 3 : viewport - 28;
    openingCard.style.setProperty('--card-height', `${lerp(initialHeight, viewport - 28, expand)}px`);
    openingCard.style.setProperty('--scale', scale);
    openingCard.style.setProperty('--angle', `${lerp(-4, 0, expand)}deg`);
    openingCard.style.setProperty('--k', 1 / scale);
    ka.style.setProperty('--word-y', `${-viewport * .8 * clamp(open / .45)}px`);
    sa.style.setProperty('--word-y', `${-viewport * 1.15 * clamp(open / .65)}px`);
    opening.classList.toggle('is-opening', open > .12);
    landing.dataset.scene = open < .23 ? 'top' : 'page';

    const at = progress(apps, appFrame);
    const center = word => appFrame.clientHeight / 2 - (word.offsetTop + word.offsetHeight / 2);
    wordList.style.setProperty('--words-y', `${lerp(center(words[0]), center(words.at(-1)), at)}px`);
    const current = Math.round(at * (words.length - 1));
    if (current !== selected) {
        selected = current;
        words.forEach((word, i) => word.toggleAttribute('data-on', i === current));
        apps.style.setProperty('--tint', tints[current]);
    }
}

function requestUpdate() {
    if (!frameId && !reduce.matches) frameId = requestAnimationFrame(update);
}

function setMotion() {
    landing.toggleAttribute('data-motion', !reduce.matches);
    if (reduce.matches) {
        cancelAnimationFrame(frameId);
        frameId = 0;
        [openingCard, ka, sa, wordList, apps].forEach(el => el.removeAttribute('style'));
        delete landing.dataset.scene;
        opening.classList.remove('is-opening');
        selected = -1;
    } else requestUpdate();
}

addEventListener('scroll', requestUpdate, {passive: true});
addEventListener('resize', requestUpdate);
reduce.addEventListener('change', setMotion);
document.fonts.ready.then(requestUpdate);
setMotion();

wordList.addEventListener('focusin', event => {
    if (reduce.matches || !event.target.matches(':focus-visible')) return;
    const item = event.target.closest('.wd-item');
    const i = words.indexOf(item);
    if (i < 0 || i === selected) return;
    const start = apps.getBoundingClientRect().top + scrollY;
    scrollTo({top: start + (apps.offsetHeight - appFrame.offsetHeight) * i / (words.length - 1), behavior: 'instant'});
});

menu.addEventListener('click', event => {
    if (event.target.closest('a')) menu.open = false;
});
addEventListener('keydown', event => {
    if (event.key === 'Escape' && menu.open) {
        menu.open = false;
        menu.querySelector('summary').focus();
    }
});
