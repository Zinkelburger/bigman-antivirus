(() => {
    if (globalThis.__bigmanStarted) return;
    globalThis.__bigmanStarted = true;
    const ads = globalThis.BigmanSearchAds;
    const topFrame = window === window.top;
    let detector;
    let settings = {};
    let results = { total: 0, suspicious: 0, details: [], incomplete: true, lastScanTime: null, ads: null };
    let timer;
    let scanning = false;
    let again = false;
    let showHidden = false;
    async function configure() {
        const reply = await chrome.runtime.sendMessage({ action: 'getSettings' });
        if (!reply?.settings) throw new Error('Extension settings unavailable');
        settings = reply.settings;
        detector = new globalThis.BigmanLinkDetector(undefined, settings);
    }
    function engine() { return topFrame ? ads.engineFor(location.href) : null; }
    // Every element that is a hyperlink: <a>, image-map <area> and SVG <a>.
    const LINKS = 'a[href], area[href], a[*|href]';
    function hrefOf(link) {
        if (typeof link.href === 'string') return link.href;
        const raw = link.href?.baseVal ?? link.getAttribute('href') ?? link.getAttributeNS('http://www.w3.org/1999/xlink', 'href');
        if (!raw) return '';
        try { return new URL(raw, document.baseURI).href; } catch { return raw; }
    }
    const isLink = node => node instanceof Element && (node.localName === 'a' || node.localName === 'area') && !!hrefOf(node);
    // What the link shows: its text, or for an image link the picture's alt text, its label or title.
    function visibleText(link) {
        const text = link.textContent || '';
        if (text.trim()) return text;
        return link.querySelector('img[alt]')?.alt || link.getAttribute('aria-label') || link.getAttribute('alt') || link.getAttribute('title') || '';
    }
    // A results page's own links (its redirects, ad clicks) show the result's
    // address, not their own, so the visible-address rule does not apply to them.
    function analyze(link, href = hrefOf(link), text = visibleText(link)) {
        let own = false;
        if (engine()) try { const host = new URL(href, document.baseURI).hostname; own = host === location.hostname || ads.isRedirector(host); } catch { /* invalid; analyzeLink reports it */ }
        return detector.analyzeLink(own ? '' : text, href, document.baseURI, location.href);
    }
    // Each link's last result, kept while its address, its text, the page address and
    // the settings stay the same, so a page that keeps changing costs only what changed.
    let checked = new WeakMap();
    let checkedFor = '';

    // Notes Bigman puts on a page sit outside <body> in a closed shadow root, so the
    // page's scripts and styles leave them alone.
    const NOTICE_CSS = 'div{display:flex;align-items:center;gap:10px;max-width:calc(100vw - 32px);box-sizing:border-box;padding:8px 10px 8px 14px;border-radius:8px;background:#1c1917;color:#fafaf9;border:1px solid #d97706;font:14px/1.4 system-ui,sans-serif;box-shadow:0 4px 16px rgba(0,0,0,.3)}'
        + 'button{font:inherit;cursor:pointer;border-radius:6px;border:1px solid #a8a29e;background:transparent;color:inherit;padding:3px 10px}'
        + 'button:focus-visible{outline:2px solid #fbbf24;outline-offset:2px}'
        + '.close{border:0;padding:3px 6px;font-size:18px;line-height:1}';
    function closeButton(onclick) {
        const close = document.createElement('button');
        close.type = 'button';
        close.className = 'close';
        close.setAttribute('aria-label', 'Close');
        close.textContent = '×';
        close.onclick = onclick;
        return close;
    }

    // Sponsored results: marked or hidden in place; the page itself is not changed otherwise.
    let notice = null;
    let noticeCount = 0;
    let noticeClosed = false;
    function markAds() {
        const name = engine();
        const chosen = settings.searchAds || 'highlight';
        const mode = !name ? 'off' : chosen === 'hide' && showHidden ? 'highlight' : chosen;
        const found = mode === 'off' ? [] : ads.findAds(document, name);
        const current = new Set(found);
        for (const el of document.querySelectorAll('[data-bigman-ad]')) if (!current.has(el)) el.removeAttribute('data-bigman-ad');
        for (const el of found) if (el.getAttribute('data-bigman-ad') !== mode) el.setAttribute('data-bigman-ad', mode);
        showNotice(mode === 'hide' ? found.length : 0);
        return name ? { engine: name, mode, count: found.length } : null;
    }
    function showNotice(count) {
        if (count === noticeCount) return;
        noticeCount = count;
        notice?.remove();
        notice = null;
        if (!count || noticeClosed) return;
        notice = document.createElement('bigman-ad-notice');
        const shadow = notice.attachShadow({ mode: 'closed' });
        const style = document.createElement('style');
        style.textContent = ':host{all:initial;position:fixed;z-index:2147483647;left:16px;bottom:16px}' + NOTICE_CSS;
        const box = document.createElement('div');
        box.setAttribute('role', 'status');
        const text = document.createElement('span');
        text.textContent = `Bigman hid ${count} sponsored ${count === 1 ? 'result' : 'results'}.`;
        const show = document.createElement('button');
        show.type = 'button';
        show.textContent = 'Show them';
        show.onclick = () => { showHidden = true; schedule(); };
        const close = closeButton(() => { noticeClosed = true; notice?.remove(); notice = null; });
        box.append(text, show, close);
        shadow.append(style, box);
        document.documentElement.append(notice);
    }

    // ClickFix: a note at the top of the page, before you follow its instructions.
    // A page that removes it gets it back on the next check; one you close stays closed.
    let pageNotice = null;
    let pageNoticeClosed = false;
    function showPageNotice(finding) {
        if (!finding) { pageNotice?.remove(); pageNotice = null; return; }
        if (pageNoticeClosed || pageNotice?.isConnected) return;
        pageNotice = document.createElement('bigman-page-notice');
        const shadow = pageNotice.attachShadow({ mode: 'closed' });
        const style = document.createElement('style');
        style.textContent = ':host{all:initial;position:fixed;z-index:2147483647;left:16px;right:16px;top:16px}' + NOTICE_CSS + 'p{margin:0 0 4px}';
        const box = document.createElement('div');
        box.setAttribute('role', 'alert');
        const text = document.createElement('section');
        const reason = document.createElement('p');
        reason.textContent = `Bigman: ${finding.reason}`;
        const evidence = document.createElement('p');
        evidence.textContent = `The page says: "${finding.details.evidence}"`;
        text.append(reason, evidence);
        box.append(text, closeButton(() => { pageNoticeClosed = true; pageNotice?.remove(); pageNotice = null; }));
        shadow.append(style, box);
        document.documentElement.append(pageNotice);
    }
    // Documentation shows the command it asks you to paste; ClickFix puts it on the clipboard unseen.
    // Shown means drawn: a command in an element that is hidden, transparent, without size or
    // placed off the page is not one the page shows you, so adding one does not avoid the note.
    function drawn(el) {
        if (typeof el.checkVisibility !== 'function') return true;
        if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true })) return false;
        const box = el.getBoundingClientRect();
        return box.width >= 8 && box.height >= 8 && box.right + window.scrollX > 0 && box.bottom + window.scrollY > 0;
    }
    function showsCommand() {
        for (const el of document.querySelectorAll('pre, code, samp')) {
            const text = el.textContent.trim();
            if (text.length >= 8 && /\S\s+\S/.test(text) && drawn(el)) return true;
        }
        return false;
    }
    // The page's words, one text node at a time. Reading them this way needs no
    // layout (innerText lays out the whole page each time), so a page that keeps
    // changing stays cheap to check; text that is not shown yet is read too.
    function pageText() {
        const root = document.body || document.documentElement;
        const skip = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE']);
        const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, { acceptNode: node => (skip.has(node.parentElement?.tagName) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT) });
        const parts = [];
        let size = 0;
        while (size < 200000 && walker.nextNode()) { parts.push(walker.currentNode.nodeValue); size += walker.currentNode.nodeValue.length + 1; }
        return parts.join(' ');
    }

    async function scan() {
        if (scanning) { again = true; return; }
        scanning = true;
        try {
            await configure();
            const adInfo = markAds();
            // Exceptions expire, so results are not kept across minutes.
            const context = JSON.stringify([location.href, settings.blockedDomains, settings.blockedUrls, settings.exceptions, Math.floor(Date.now() / 60000)]);
            if (context !== checkedFor) { checked = new WeakMap(); checkedFor = context; }
            const all = [...document.querySelectorAll(LINKS)];
            const links = all.slice(0, 3000);
            const next = { total: links.length, suspicious: 0, details: [], incomplete: all.length > links.length, lastScanTime: new Date().toISOString(), ads: adInfo };
            for (const link of links) {
                const href = hrefOf(link), text = visibleText(link);
                let last = checked.get(link);
                if (!last || last.href !== href || last.text !== text) { last = { href, text, result: analyze(link, href, text) }; checked.set(link, last); }
                const { result } = last;
                if (result.level === 'unavailable') next.incomplete = true;
                if (result.isSuspicious) {
                    next.suspicious++;
                    next.details.push({ text: text.slice(0, 500), url: href, ...result });
                    if (link.getAttribute('data-bigman-warning') !== result.reason) link.setAttribute('data-bigman-warning', result.reason);
                } else link.removeAttribute('data-bigman-warning');
            }
            // The words first: whether a command is drawn needs layout, so it is asked only of a page that reads like ClickFix.
            const instructions = detector.analyzePage(pageText());
            const page = instructions && !showsCommand() ? instructions : null;
            showPageNotice(page);
            if (page) { next.suspicious++; next.details.push({ text: 'Page instructions', url: location.href, ...page }); }
            results = next;
            chrome.runtime.sendMessage({ action: 'badge', count: next.suspicious, incomplete: next.incomplete }).catch(() => {});
        } catch (error) {
            results = { ...results, incomplete: true, error: error.message };
        } finally {
            scanning = false;
            if (again) { again = false; schedule(); }
        }
    }
    // Waits for the page to settle, but no longer than a second: a page that changes
    // all the time (a clock, a feed, one built to keep the check waiting) is still checked.
    let waitingSince = 0;
    function schedule() {
        const now = Date.now();
        if (!timer) waitingSince = now;
        clearTimeout(timer);
        timer = setTimeout(() => { timer = null; scan(); }, Math.max(0, Math.min(200, waitingSince + 1000 - now)));
    }
    const observer = new MutationObserver(schedule);
    observer.observe(document.documentElement, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['href'] });
    // Re-evaluate the current href at interaction time, including image-only links.
    function intercept(event) {
        if (!event.isTrusted) return;
        const link = event.composedPath().find(isLink);
        if (!link) return;
        rememberAdClick(event, link);
        const result = detector && analyze(link);
        if (!result || result.isSuspicious) {
            event.preventDefault(); event.stopImmediatePropagation();
            chrome.runtime.sendMessage({ action: 'warn', url: hrefOf(link), reason: result?.reason || 'Link check is not ready', rule: result?.rule || 'check.unavailable' }).catch(() => {});
        } else if (result.rule === 'domain.claimed') rememberClaim(event, link, result);
        else forgetClaim(event, link);
    }
    function opensNewTab(event, link) {
        const target = link.target?.baseVal ?? link.target ?? '';
        return event.type === 'auxclick' || !!(event.ctrlKey || event.metaKey || event.shiftKey) || String(target || document.querySelector('base[target]')?.target || '').toLowerCase() === '_blank';
    }
    // A link whose text names a site its address does not show (a short link, a
    // newsletter's tracker): the pages it opens are checked against the text, as an ad's are.
    let claimed = false;
    function rememberClaim(event, link, result) {
        if (!topFrame || engine() || (event.type === 'auxclick' && event.button !== 1)) return;
        const record = { action: 'adClick', kind: 'link', shown: [result.details.visibleDomain], via: [result.details.actualDomain], newTab: opensNewTab(event, link) };
        // After the page's own handlers: a click the page handles itself opens nothing.
        setTimeout(() => { if (!event.defaultPrevented) { claimed = true; chrome.runtime.sendMessage(record).catch(() => {}); } }, 0);
    }
    // Any other link followed from a page that made a claim: a claim whose page never
    // opened (a download, a load you stopped) does not follow you to where this one goes.
    function forgetClaim(event, link) {
        if (!claimed || !topFrame || engine() || (event.type === 'auxclick' && event.button !== 1)) return;
        const newTab = opensNewTab(event, link);
        setTimeout(() => { if (!event.defaultPrevented) chrome.runtime.sendMessage(newTab ? { action: 'adClick', notAd: true, newTab } : { action: 'adClear' }).catch(() => {}); }, 0);
    }
    // An ad click records where the ad said it leads, so the page it opens can be
    // compared with that. Any other click on a results page forgets the last ad.
    // Ads count whatever the display setting, and before the first scan marks them.
    function rememberAdClick(event, link) {
        const name = engine();
        if (!name || (event.type === 'auxclick' && event.button !== 1)) return;
        const newTab = opensNewTab(event, link);
        const unit = link.closest('[data-bigman-ad]') || ads.findAds(document, name).find(u => u === link || u.contains(link));
        // A non-ad link opened in a new tab still takes its place in line, so the next new tab is not given an ad's record.
        if (!unit) { chrome.runtime.sendMessage(newTab ? { action: 'adClick', notAd: true, newTab } : { action: 'adClear' }).catch(() => {}); return; }
        const { shown, via } = ads.destinationsFor(link, unit, name);
        chrome.runtime.sendMessage({ action: 'adClick', shown, via, newTab }).catch(() => {});
    }
    // Each top-level page a tab opens after an ad click: the site the ad showed ends
    // the check, an engine or declared tracking page is a step on the way, and any
    // other site gets the warning. Back, forward and reload are not new arrivals.
    async function checkLanding() {
        if (!topFrame) return;
        if (engine()) { chrome.runtime.sendMessage({ action: 'adClear', all: true }).catch(() => {}); return; }
        const navigation = performance.getEntriesByType?.('navigation')?.[0]?.type;
        if (navigation === 'back_forward' || navigation === 'reload') return;
        const host = location.hostname.toLowerCase();
        if (!host || ads.isRedirector(host)) return;
        const reply = await chrome.runtime.sendMessage({ action: 'adLanding' });
        if (!reply?.key) return;
        const done = () => chrome.runtime.sendMessage({ action: 'adLanded', key: reply.key }).catch(() => {});
        if (!detector) await configure();
        const has = list => (list || []).some(h => detector.sameSite(h, host));
        const { shown = [], via = [], from, kind } = reply.record;
        if (!shown.length || has(shown) || detector.exceptions[host] > Date.now()) { done(); return; }
        if (has(via)) return;
        done();
        chrome.runtime.sendMessage(kind === 'link' ? {
            action: 'warn', here: true, url: location.href, back: from, rule: 'link.landing-mismatch',
            reason: `The link you opened showed ${shown[0]}, but it brought you to ${host}. A link's text can name one site while the link leads to another. Do not sign in, download anything or paste commands on this page unless you are sure it is the site you meant.`
        } : {
            action: 'warn', here: true, url: location.href, back: from, rule: 'ad.landing-mismatch',
            reason: `This sponsored search result showed ${shown[0]}, but it brought you to ${host}. Ads can show one address and send you to another. Do not download anything or paste commands from this page unless you are sure it is the real site.`
        }).catch(() => {});
    }
    document.addEventListener('click', intercept, true);
    document.addEventListener('auxclick', intercept, true);
    chrome.runtime.onMessage.addListener((request, _sender, respond) => {
        if (request.action === 'getScanResults') { respond({ success: true, results }); return false; }
        if (request.action === 'rescan') { scan().then(() => respond({ success: true, results })); return true; }
        return false;
    });
    checkLanding().catch(() => {});
    schedule();
})();
