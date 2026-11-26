/** @jest-environment jsdom */
// Link checks as content.js runs them on a page: which elements are links, what
// text they show, and what a click sends.
const fs = require('fs');
const LinkDetector = require('../link-detector');
const SearchAds = require('../search-ads');
const source = fs.readFileSync(require.resolve('../content.js'), 'utf8');
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const wait = () => sleep(350);

const shadows = new WeakMap();
const attach = Element.prototype.attachShadow;
Element.prototype.attachShadow = function (init) { const root = attach.call(this, init); shadows.set(this, root); return root; };

function load(href, { settings = {}, landing = {} } = {}) {
    delete globalThis.__bigmanStarted;
    const sent = [];
    const handlers = {};
    const add = jest.spyOn(document, 'addEventListener').mockImplementation(function (type, fn, options) {
        handlers[type] = fn;
        return EventTarget.prototype.addEventListener.call(this, type, fn, options);
    });
    global.chrome = {
        runtime: {
            sendMessage: jest.fn(async request => {
                sent.push(request);
                if (request.action === 'getSettings') return { settings };
                if (request.action === 'adLanding') return landing;
                return {};
            }),
            onMessage: { addListener: () => {} }
        }
    };
    global.BigmanLinkDetector = LinkDetector;
    global.BigmanSearchAds = SearchAds;
    const url = new URL(href);
    new Function('location', source)({ href: url.href, hostname: url.hostname });
    add.mockRestore();
    // jsdom cannot make a trusted event, so clicks go straight to content.js's handler.
    const press = (link, init = {}) => {
        const event = { isTrusted: true, type: 'click', button: 0, composedPath: () => [link, document.body], defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() {}, ...init };
        handlers[event.type](event);
        return event;
    };
    return { sent, press, of: action => sent.filter(m => m.action === action) };
}
const flagged = id => document.getElementById(id).hasAttribute('data-bigman-warning');

afterEach(() => {
    const html = document.createElement('html');
    html.append(document.createElement('head'), document.createElement('body'));
    document.replaceChild(html, document.documentElement);
});

test('an image link is read by its alt text', async () => {
    document.body.innerHTML = '<a id="pic" href="https://evil.example/login"><img alt="https://www.paypal.com/signin" src="data:,"></a>'
        + '<a id="logo" href="https://www.paypal.com/"><img alt="PayPal" src="data:,"></a>'
        + '<a id="label" href="https://evil.example/" aria-label="www.paypal.com"><svg></svg></a>';
    const page = load('https://news.example.org/');
    await wait();
    expect([flagged('pic'), flagged('logo'), flagged('label')]).toEqual([true, false, true]);
    const event = page.press(document.getElementById('pic'));
    expect(event.defaultPrevented).toBe(true);
    expect(page.of('warn')[0]).toMatchObject({ url: 'https://evil.example/login', rule: 'domain.mismatch' });
});

test('image-map areas and SVG links are links too', async () => {
    document.body.innerHTML = '<img usemap="#m" src="data:,"><map name="m"><area id="area" href="https://paypa1.com/" alt="Pay"></map>'
        + '<svg><a id="svg" href="https://paypa1.com/"><text>Pay</text></a></svg>';
    const page = load('https://news.example.org/');
    await wait();
    expect([flagged('area'), flagged('svg')]).toEqual([true, true]);
    for (const id of ['area', 'svg']) expect(page.press(document.getElementById(id)).defaultPrevented).toBe(true);
    expect(page.of('warn').map(w => w.url)).toEqual(['https://paypa1.com/', 'https://paypa1.com/']);
});

test('a mail page\'s own redirect that carries the address in its text is not flagged', async () => {
    document.body.innerHTML = '<a id="wrapped" href="https://www.google.com/url?q=https://example.org/report&amp;sa=D">https://example.org/report</a>'
        + '<a id="other" href="https://www.google.com/url?q=https://evil.example/&amp;sa=D">https://www.paypal.com/</a>';
    const page = load('https://mail.google.com/mail/u/0/');
    await wait();
    expect([flagged('wrapped'), flagged('other')]).toEqual([false, true]);
    expect(page.press(document.getElementById('wrapped')).defaultPrevented).toBe(false);
});

test('a short link is let through, and the page it opens is checked against its text', async () => {
    document.body.innerHTML = '<a id="short" href="https://t.co/AbCd" target="_blank"><span>https://</span>example.org/a…</a><a id="handled" href="https://t.co/Ef">example.org/b</a>';
    const page = load('https://x.com/someone/status/1');
    await wait();
    expect(flagged('short')).toBe(false);
    expect(page.press(document.getElementById('short')).defaultPrevented).toBe(false);
    // A click the page handles itself opens nothing, so nothing is recorded.
    const handled = document.getElementById('handled');
    page.press(handled, { defaultPrevented: true });
    await sleep(10);
    expect(page.of('adClick')).toEqual([{ action: 'adClick', kind: 'link', shown: ['example.org'], via: ['t.co'], newTab: true }]);
});

test('a claim whose page never opened is not carried to the next link you follow', async () => {
    // The short link started a download, or its page was stopped before it loaded:
    // the next link from the same page goes to a site its text names, and is no claim's landing.
    document.body.innerHTML = '<a id="short" href="https://t.co/AbCd">example.org/a</a><a id="bank" href="https://www.bank.example/login">Sign in to your bank</a>';
    const page = load('https://news.example.org/');
    await wait();
    page.press(document.getElementById('short'));
    await sleep(10);
    expect(page.of('adClick')).toHaveLength(1);
    page.press(document.getElementById('bank'));
    await sleep(10);
    const last = page.sent.filter(m => ['adClick', 'adClear'].includes(m.action)).at(-1);
    expect(last).toEqual({ action: 'adClear' });
});

test('a link that brought you somewhere other than its text said is replaced by a warning', async () => {
    const record = { kind: 'link', shown: ['example.org'], via: ['t.co'], from: 'https://x.com/someone/status/1', created: Date.now() };
    let page = load('https://login.other.example/', { landing: { key: 'ad:5', record } });
    await wait();
    const [warn] = page.of('warn');
    expect(warn).toMatchObject({ here: true, rule: 'link.landing-mismatch', url: 'https://login.other.example/', back: record.from });
    expect(warn.reason).toContain('The link you opened showed example.org, but it brought you to login.other.example.');
    page = load('https://www.example.org/a', { landing: { key: 'ad:5', record } });
    await wait();
    expect(page.of('warn')).toEqual([]);
    expect(page.of('adLanded')).toHaveLength(1);
});

test('a page that never stops changing is still checked', async () => {
    document.body.innerHTML = '<p id="clock">0</p>';
    load('https://news.example.org/');
    const clock = document.getElementById('clock');
    const ticker = setInterval(() => { clock.textContent = String(Date.now()); }, 50);
    try {
        await sleep(100);
        document.body.insertAdjacentHTML('beforeend', '<a id="late" href="https://paypa1.com/">Pay</a>');
        await sleep(1500);
        expect(flagged('late')).toBe(true);
    } finally { clearInterval(ticker); }
});

describe('ClickFix', () => {
    const lure = "<h1>I'm not a robot</h1>\n<p>Verification Steps</p>\n<ol><li>Press Windows Button \"⊞\" + R</li>\n<li>Press CTRL + V</li>\n<li>Press Enter</li></ol>";
    // jsdom has no innerText, so content.js reads textContent: the line breaks keep the steps apart.
    const notice = () => document.querySelector('bigman-page-notice');
    test('a page that asks you to paste into the Run box says so on the page', async () => {
        document.body.innerHTML = lure;
        load('https://verify.example/');
        await wait();
        const root = shadows.get(notice());
        expect(root.textContent).toContain('paste something it does not show you');
        expect(root.textContent).toContain('The page says: "Windows Button \"⊞\" + R Press CTRL + V"');
        // A page that removes the note gets it back; a note you close stays closed.
        notice().remove();
        await wait();
        expect(notice()).not.toBeNull();
        shadows.get(notice()).querySelector('button.close').dispatchEvent(new MouseEvent('click', { bubbles: true }));
        document.body.append(document.createElement('p'));
        await wait();
        expect(notice()).toBeNull();
    });
    test('documentation that shows the command it asks you to paste gets no note', async () => {
        document.body.innerHTML = lure + '<pre><code>winget install Example.Tool</code></pre>';
        load('https://docs.example/');
        await wait();
        expect(notice()).toBeNull();
    });
    test('a command the page does not draw is not one it shows you', async () => {
        // jsdom has no layout: stand in for the browser's answer about what is drawn.
        const proto = window.Element.prototype;
        const box = proto.getBoundingClientRect;
        proto.checkVisibility = function () { return !this.closest('[hidden], .unseen'); };
        proto.getBoundingClientRect = function () {
            if (this.closest('.offpage')) return { width: 200, height: 20, right: -9800, bottom: 20 };
            if (this.closest('.nosize')) return { width: 0, height: 0, right: 0, bottom: 0 };
            return { width: 200, height: 20, right: 200, bottom: 20 };
        };
        try {
            for (const hiding of ['hidden', 'class="unseen"', 'class="offpage"', 'class="nosize"']) {
                document.body.innerHTML = lure + `<pre ${hiding}><code>winget install Example.Tool</code></pre>`;
                load('https://verify.example/');
                await wait();
                expect([hiding, notice() !== null]).toEqual([hiding, true]);
                notice().remove();
            }
            // Drawn, it is documentation again.
            document.body.innerHTML = lure + '<pre><code>winget install Example.Tool</code></pre>';
            load('https://docs.example/');
            await wait();
            expect(notice()).toBeNull();
        } finally {
            delete proto.checkVisibility;
            proto.getBoundingClientRect = box;
        }
    });
});
