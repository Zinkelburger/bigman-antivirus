// Run with BIGMAN_PLAYWRIGHT_MODULE pointing to a local playwright installation.
const { chromium } = require(process.env.BIGMAN_PLAYWRIGHT_MODULE || 'playwright');
const path = require('path');
const assert = require('assert');
const manifest = require(path.resolve('browser-extension/manifest.json'));
// A page with the extension's content scripts, as the manifest declares them, and a stand-in for the extension's messages.
async function open(browser, html) {
    const page = await browser.newPage();
    await page.route('**/*', route => route.abort());
    await page.setContent(html);
    await page.evaluate(() => {
        window.messages = [];
        window.chrome = { runtime: { sendMessage: async m => { window.messages.push(m); return m.action === 'getSettings' ? { settings: {} } : {}; }, onMessage: { addListener: () => {} } } };
    });
    for (const file of manifest.content_scripts[0].js) await page.addScriptTag({ path: path.resolve('browser-extension', file) });
    return page;
}
const warned = (page, url) => page.evaluate(u => messages.some(m => m.action === 'warn' && m.url === u), url);
(async () => {
    const browser = await chromium.launch({ executablePath: process.env.BIGMAN_CHROME || '/usr/bin/google-chrome', headless: true, args: ['--no-sandbox'] });
    try {
        let page = await open(browser, '<h1>Link check fixture</h1><a id="image" href="https://microsft.com"><img alt="Open image link"></a><a id="mutable" href="https://example.org">Open link</a>'
            + '<p><a id="swap" href="https://www.paypal.com/" onmousedown="this.href=\'https://evil.example/\'">https://www.paypal.com/</a></p>'
            + '<p><a id="alt" href="https://evil.example/login"><img alt="https://www.paypal.com/signin"></a></p>'
            + '<svg width="60" height="20"><a id="svg" href="https://paypa1.com/"><rect width="60" height="20" fill="#888"/></a></svg>');
        await page.waitForSelector('#image[data-bigman-warning]');
        await page.click('#image');
        assert(await warned(page, 'https://microsft.com/'));
        assert.equal(page.url(), 'about:blank');
        await page.evaluate(() => document.getElementById('mutable').href = 'https://microsft.com');
        await page.waitForSelector('#mutable[data-bigman-warning]');
        await page.evaluate(() => document.getElementById('mutable').href = 'https://example.org');
        await page.waitForFunction(() => !document.getElementById('mutable').hasAttribute('data-bigman-warning'));
        // The address a page swaps in on mousedown is the one checked at the click.
        assert(!await page.evaluate(() => document.getElementById('swap').hasAttribute('data-bigman-warning')));
        await page.click('#swap');
        assert(await warned(page, 'https://evil.example/'));
        assert.equal(page.url(), 'about:blank');
        // An image link is read by its alt text; an SVG link is a link.
        await page.waitForSelector('#alt[data-bigman-warning]', { state: 'attached' });
        await page.waitForSelector('#svg[data-bigman-warning]', { state: 'attached' });
        await page.click('#svg rect');
        assert(await warned(page, 'https://paypa1.com/'));
        assert.equal(page.url(), 'about:blank');
        await page.close();

        // ClickFix: a note on the page, and none on documentation that shows its command.
        const lure = '<h1>I\'m not a robot</h1><p>Verification Steps</p><ol><li>Press Windows Button "⊞" + R</li><li>Press CTRL + V</li><li>Press Enter</li></ol>';
        page = await open(browser, lure);
        await page.waitForSelector('bigman-page-notice', { state: 'attached' });
        await page.close();
        page = await open(browser, lure + '<pre><code>winget install Example.Tool</code></pre><a href="https://example.org/">x</a>');
        await page.waitForFunction(() => messages.some(m => m.action === 'badge'));
        assert.equal(await page.$('bigman-page-notice'), null);
        await page.close();
        console.log('PASS: built extension bundle in a real browser: image-link and SVG-link clicks, href mutation and mousedown swap, ClickFix note');
    } finally { await browser.close(); }
})().catch(e => { console.error(e); process.exit(1); });
