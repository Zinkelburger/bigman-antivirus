const { getDomain, parse } = require('tldts');
const punycode = require('punycode/');
const defaults = require('./config/brand-domains.json');

// Letters of other scripts that look like Latin ones (from Unicode's confusables
// data), and Latin sequences that read as one letter at a glance.
const CONFUSABLES = {
    'а': 'a', 'с': 'c', 'ԁ': 'd', 'е': 'e', 'һ': 'h', 'і': 'i', 'ј': 'j', 'к': 'k', 'ӏ': 'l', 'о': 'o', 'р': 'p', 'ԛ': 'q', 'ѕ': 's', 'у': 'y', 'х': 'x', 'ԝ': 'w', 'ү': 'y',
    'α': 'a', 'ε': 'e', 'ι': 'i', 'κ': 'k', 'ν': 'v', 'ο': 'o', 'ρ': 'p', 'τ': 't', 'υ': 'u', 'χ': 'x',
    'օ': 'o', 'ո': 'n', 'ս': 'u', 'հ': 'h', 'ց': 'g',
    'ı': 'i', 'ɑ': 'a', 'ɡ': 'g', 'ɩ': 'i', 'ʏ': 'y'
};
const ASCII_LOOKALIKES = [[/rn/g, 'm'], [/vv/g, 'w'], [/0/g, 'o'], [/1/g, 'l']];
// Scripts a hostname label may combine: Japanese, Chinese and Korean writing mix
// Han with their own scripts and Latin. Any other mix can imitate a Latin name.
const SCRIPTS = ['Latin', 'Cyrillic', 'Greek', 'Armenian', 'Georgian', 'Cherokee', 'Han', 'Hiragana', 'Katakana', 'Hangul', 'Bopomofo', 'Arabic', 'Hebrew', 'Thai', 'Devanagari']
    .map(name => [name, new RegExp(`\\p{Script=${name}}`, 'u')]);
const ALLOWED_MIXES = [['Latin', 'Han', 'Hiragana', 'Katakana'], ['Latin', 'Han', 'Bopomofo'], ['Latin', 'Han', 'Hangul']];

// Stable, locally evaluated rules. Network reputation lookups and AI are not used.
class LinkDetector {
    constructor(config = defaults, settings = {}) {
        this.config = config;
        this.blocked = new Set(settings.blockedDomains || []);
        this.urls = new Set(settings.blockedUrls || []);
        this.exceptions = settings.exceptions || {};
        this.brands = Object.entries(config.brandDomains);
        // Common names are also ordinary words or project prefixes ("steam-cleaning", "python-poetry").
        const common = new Set(config.commonNames || []);
        // Names a lookalike imitates: each brand, and the name part of its domains
        // when that is distinctive (not "x", "td", "meta" or a common name).
        this.names = new Map();
        for (const [brand, domains] of this.brands) {
            this.names.set(brand, brand);
            for (const d of domains) {
                const label = parse(d).domainWithoutSuffix;
                if (label && label.length >= 6 && !common.has(label) && !this.names.has(label)) this.names.set(label, brand);
            }
        }
        // Names nobody uses for anything else, so the name alone on another domain
        // imitates the brand; and addresses that were used for it, from published reports.
        this.coined = new Set(config.coinedNames || []);
        // Honest sites that carry one all the same.
        this.elsewhere = new Set(config.coinedElsewhere || []);
        this.reported = new Map(Object.entries(config.reportedDomains || {}));
        // Names that still read as the brand when joined to other words with hyphens.
        this.hyphenNames = new Map([...this.names].filter(([name]) => !common.has(name)));
        // Each protected domain and the brands that own it; the strings that find it inside a longer address.
        this.owners = new Map();
        this.canonicals = [];
        for (const [brand, domains] of this.brands) for (const d of domains) {
            if (!this.owners.has(d)) this.owners.set(d, new Set());
            this.owners.get(d).add(brand);
            this.canonicals.push({ canonical: d, brand, dotted: `.${d}.`, joined: `${d}-`, dotJoined: `.${d}-` });
        }
        // A page has thousands of links to a few hosts: each host is checked once per detector.
        this.hostCache = new Map();
    }
    registrable(host) { return getDomain(host, { allowPrivateDomains: true }) || host; }
    isCanonical(host, domains) { return domains.some(d => host === d || host.endsWith('.' + d)); }
    /** The brands whose own domain list has this host or a parent of it. */
    brandsOf(host) {
        const found = new Set();
        for (let h = String(host).toLowerCase().replace(/\.$/, ''); h; h = h.slice(h.indexOf('.') + 1 || h.length)) {
            for (const brand of this.owners.get(h) || []) found.add(brand);
        }
        return found;
    }
    /** True when a protected brand's own domain list has this host. */
    isProtected(host) { return this.brandsOf(host).size > 0; }
    /** The same site: one registrable domain, or two domains of one brand. */
    sameSite(a, b) {
        a = String(a).toLowerCase().replace(/\.$/, ''); b = String(b).toLowerCase().replace(/\.$/, '');
        if (this.registrable(a) === this.registrable(b)) return true;
        const other = this.brandsOf(b);
        return [...this.brandsOf(a)].some(brand => other.has(brand));
    }
    distance(a, b) {
        let prev = Array.from({ length: b.length + 1 }, (_, i) => i);
        for (let i = 1; i <= a.length; i++) {
            const next = [i];
            for (let j = 1; j <= b.length; j++) next[j] = Math.min(next[j - 1] + 1, prev[j] + 1, prev[j - 1] + (a[i - 1] !== b[j - 1]));
            prev = next;
        }
        return prev[b.length];
    }
    skeleton(text) {
        if (/^[\x00-\x7f]*$/.test(text)) return text.toLowerCase();
        return [...text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()].map(c => CONFUSABLES[c] || c).join('');
    }

    /**
     * The host a link's text says it leads to. A link's text claims an address when
     * it contains an address with a scheme, a www. host or a host with a path, or
     * when a host is the whole text (search results add "› path" breadcrumbs). A host
     * mentioned in a sentence ("Amazon.com reports…") claims nothing, and a file name
     * the link's own address contains ("install.sh") is a file, not a site.
     */
    claimedHost(text, u) {
        // Format characters (zero-width spaces, soft hyphens) are invisible and runs of spaces show as one.
        const visible = String(text || '').replace(/\p{Cf}/gu, '').replace(/\s+/g, ' ').trim().slice(0, 2048);
        const clean = word => word.replace(/^[([{<"'«‹“‘]+/u, '').replace(/[.,;:!?)\]}>"'»›…”’]+$/u, '');
        const words = visible.split(/\s+/).map(clean).filter(Boolean);
        for (const word of words) {
            if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(word)) continue;
            try { const host = new URL(word).hostname.toLowerCase().replace(/\.$/, ''); if (host) return host; } catch { /* not an address */ }
        }
        const whole = visible.split(/[›»]/)[0].split(/\s+/).map(clean).filter(Boolean);
        const target = decodeURIComponentSafe(u.pathname + u.search).toLowerCase();
        for (const word of words) {
            const m = word.match(/^([\p{L}\p{N}.-]+)(?::\d+)?([/?#].*)?$/u);
            if (!m || !m[1].includes('.')) continue;
            let host;
            try { host = new URL(`http://${m[1]}`).hostname.toLowerCase().replace(/\.$/, ''); } catch { continue; }
            const p = parse(host, { allowPrivateDomains: true });
            if (!p.domain || p.isIp || !(p.isIcann || p.isPrivate)) continue;
            const www = /^www\./i.test(m[1]);
            if (!m[2] && !www && target.includes(m[1].toLowerCase())) continue;
            if (www || m[2] || (whole.length === 1 && whole[0] === word)) return host;
        }
        return null;
    }
    /** Addresses carried inside this one (a redirect's destination), as URLs. */
    carried(u) {
        const found = [];
        const consider = value => {
            let v = String(value).trim();
            for (let i = 0; i < 3; i++) {
                if (/^https?:\/\//i.test(v)) { try { found.push(new URL(v)); } catch { /* not an address */ } return; }
                const next = decodeURIComponentSafe(v);
                if (next === v) return;
                v = next.trim();
            }
        };
        let n = 0;
        for (const [, value] of u.searchParams) { if (n++ >= 50) break; consider(value); }
        // Archives, mail filters and some search engines carry it in the path instead.
        const inPath = decodeURIComponentSafe(u.pathname).match(/https?:\/\/[^\s"'<>]+/i);
        if (inPath) consider(inPath[0]);
        return found.filter(e => e.hostname);
    }
    // Findings about a host itself: lookalikes of a protected address.
    hostFindings(u, details) {
        const host = u.hostname.toLowerCase().replace(/\.$/, '');
        if (!this.hostCache.has(host)) {
            if (this.hostCache.size >= 5000) this.hostCache.clear();
            this.hostCache.set(host, this.lookalike(host));
        }
        const found = this.hostCache.get(host);
        return found && this.result(found.level, found.reason, found.rule, { ...details, ...found.details });
    }
    lookalike(host) {
        const details = {};
        if (this.isProtected(host)) return null;
        let decoded;
        try { decoded = punycode.toUnicode(host); } catch { return this.result('unavailable', 'Hostname could not be decoded', 'domain.invalid-idn', details); }
        const p = parse(host, { allowPrivateDomains: true });
        const domain = p.domain || host;
        // Compared as read: Unicode labels decoded and reduced to the Latin letters they resemble.
        const read = value => { if (!value.includes('xn--')) return value; try { return this.skeleton(punycode.toUnicode(value)); } catch { return value; } };
        const label = read(p.domainWithoutSuffix || domain.split('.')[0]);
        const sub = read(p.subdomain || '');
        const skeleton = this.skeleton(decoded);
        const sameNames = name => this.names.has(name) ? this.names.get(name) : null;
        if (decoded !== host) {
            const brand = [...this.brandsOf(skeleton)][0] || sameNames(label);
            if (brand) return this.result('review', `${decoded} uses letters that look like ${this.mainDomain(brand)} but are different characters.`, 'domain.confusable', { ...details, decoded, brand });
        }
        const reported = this.reported.get(domain);
        if (reported) return this.result('review', `${domain} was made to pass for ${this.mainDomain(reported[0])}, as reported in ${reported[1]}.`, 'domain.reported', { ...details, brand: reported[0] });
        if (this.coined.has(label) && !this.elsewhere.has(domain)) return this.result('review', `${domain} has the name of ${this.mainDomain(label)}, but is not one of its own sites.`, 'domain.brand', { ...details, brand: label });
        // The brand's whole address written into a longer one: paypal.com.example.net, paypal.com-login.example.
        const dottedSub = sub && `.${sub}.`;
        for (const { canonical, brand, dotted, joined, dotJoined } of this.canonicals) {
            if ((dottedSub && dottedSub.includes(dotted)) || skeleton.startsWith(joined) || skeleton.includes(dotJoined)) return this.result('review', `The address starts with ${canonical}, but the site is ${domain}.`, 'domain.brand', { ...details, brand });
        }
        if (/^[a-z0-9-]+$/.test(label)) {
            const look = ASCII_LOOKALIKES.reduce((s, [from, to]) => s.replace(from, to), label);
            for (const [name, brand] of this.names) {
                if (name.length < 5 || label === name) continue;
                if (look === name || (Math.abs(label.length - name.length) <= 1 && this.distance(label, name) === 1)) return this.result('review', `${domain} is one character away from ${this.mainDomain(brand)}, or uses characters that look like it.`, 'domain.typo', { ...details, brand });
            }
        }
        for (const part of [label, ...sub.split('.')]) {
            const words = part.split('-');
            if (words.length < 2) continue;
            const hit = words.find(w => this.hyphenNames.has(w));
            if (hit) return this.result('review', `${host} uses the name ${hit} but is not one of ${this.mainDomain(this.hyphenNames.get(hit))}'s own sites.`, 'domain.brand', { ...details, brand: this.hyphenNames.get(hit) });
        }
        if (decoded !== host && decoded.split('.').some(l => this.mixedScripts(l))) return this.result('review', `${decoded} mixes letters from different alphabets, which can make one address look like another.`, 'domain.mixed-script', { ...details, decoded });
        return null;
    }
    mainDomain(brand) { return this.config.brandDomains[brand]?.[0] || brand; }
    mixedScripts(label) {
        const used = new Set();
        for (const c of label) for (const [name, re] of SCRIPTS) if (re.test(c)) used.add(name);
        return used.size > 1 && !ALLOWED_MIXES.some(mix => [...used].every(s => mix.includes(s)));
    }
    /**
     * `page` is the address of the page the link is on: a page may send its links
     * through its own site's redirect, and the address that redirect carries is
     * where the link leads.
     */
    analyzeLink(text = '', href = '', base = undefined, page = undefined) {
        if (typeof href !== 'string' || href.length > 8192) return this.result('unavailable', 'URL exceeds inspection limits', 'url.limit', {});
        let u;
        try { u = new URL(href, base); } catch { return this.result('unavailable', 'Invalid or unresolved URL', 'url.invalid', {}); }
        // A no-op `javascript:void(0)` is a page's own button; its handler, not the link, does the work.
        if (u.protocol === 'javascript:' && /^javascript:\s*(?:void\s*\(?\s*0\s*\)?)?\s*;?\s*$/i.test(u.href)) return this.result('none', 'No-op script link', 'url.noop', {});
        if (['javascript:', 'data:', 'file:'].includes(u.protocol)) return this.result('review', 'Link invokes code or opens a local resource', 'url.active', { actualUrl: u.href });
        if (u.protocol === 'mailto:') {
            const visible = text.match(/[\w.+-]+@[\w.-]+\.[a-z]{2,}/i)?.[0]?.toLowerCase();
            let actual; try { actual = decodeURIComponent(u.pathname).toLowerCase(); } catch { return this.result('unavailable', 'Invalid email encoding', 'email.invalid', {}); }
            if (visible && visible !== actual) return this.result('review', 'Email address mismatch', 'email.mismatch', { visible, actual });
            return this.result('none', 'No email mismatch detected', 'email.checked', {});
        }
        if (['tel:', 'sms:'].includes(u.protocol)) {
            const visible = text.match(/\+?[\d() .-]{7,}/)?.[0];
            const normalize = s => s.replace(/\D/g, '').replace(/^1(?=\d{10}$)/, '');
            if (visible && normalize(visible) !== normalize(u.pathname.split('?')[0])) return this.result('review', 'Phone number mismatch', 'phone.mismatch', { visible, actual: u.pathname });
            return this.result('none', 'No phone mismatch detected', 'phone.checked', {});
        }
        if (!['https:', 'http:'].includes(u.protocol)) return this.result('unavailable', 'This link scheme is not inspected', 'url.unsupported', {});
        const host = u.hostname.toLowerCase().replace(/\.$/, '');
        const domain = this.registrable(host);
        const details = { actualDomain: host, registrableDomain: domain, actualUrl: u.href };
        // Explicit blocklist matches take precedence over temporary heuristic exceptions.
        const reputationUrl = new URL(u.href); reputationUrl.hash = '';
        if (this.urls.has(reputationUrl.href) || [...this.blocked].some(d => host === d || host.endsWith('.' + d))) return this.result('block', 'Matches your imported blocklist', 'list.match', details);
        if (this.exceptions[host] > Date.now()) return this.result('none', 'Temporary hostname exception', 'user.exception', details);
        if (u.username || u.password) return this.result('review', `Everything before "@" in this address is ignored: the link goes to ${host}.`, 'url.userinfo', details);
        let pageHost = null;
        try { pageHost = page ? new URL(page).hostname : null; } catch { /* no page */ }
        const own = !!pageHost && this.sameSite(host, pageHost);
        const elsewhere = this.carried(u).filter(e => !this.sameSite(e.hostname, host));
        const claim = this.claimedHost(text, u);
        let unverified = null;
        if (claim && !this.sameSite(claim, host)) {
            const leadsThere = elsewhere.some(e => this.sameSite(e.hostname, claim));
            const other = elsewhere.find(e => !this.sameSite(e.hostname, claim));
            // The page's own redirect, carrying the address the text shows, leads there.
            if (!(own && leadsThere)) {
                const actual = other && !leadsThere ? other.hostname : host;
                if (other && !leadsThere) return this.result('review', `The link text shows ${claim}, but the link leads to ${actual}.`, 'domain.mismatch', { ...details, visibleDomain: claim });
                // A file never opens a page the landing check could see, so a claim it cannot keep is checked now.
                const name = u.pathname.split('/').pop();
                const file = /\.[a-z0-9]{1,8}$/i.test(name) && !/\.(?:s?html?|xhtml|php\d?|aspx?|jsp|cgi)$/i.test(name);
                if (this.isProtected(claim) || file) return this.result('review', `The link text shows ${claim}, but the link goes to ${host}.`, 'domain.mismatch', { ...details, visibleDomain: claim });
                // Short links and newsletter trackers do not show where they lead; the page they open is checked instead.
                unverified = this.result('info', `The link text shows ${claim}; the link goes through ${host}, which does not show where it leads. Bigman checks the page it opens.`, 'domain.claimed', { ...details, visibleDomain: claim });
            }
        } else if (claim && elsewhere.length) {
            // The text shows the address of a site that passes you on to another one.
            const shown = String(text).toLowerCase();
            const hidden = elsewhere.find(e => !shown.includes(e.hostname) && !shown.includes(punycode.toUnicode(e.hostname)));
            if (hidden) return this.result('review', `The link goes to ${host}, which passes you on to ${hidden.hostname}.`, 'url.redirect', { ...details, visibleDomain: claim, redirectsTo: hidden.hostname });
        }
        const found = this.hostFindings(u, details);
        if (found) return found;
        if (own) for (const e of elsewhere) {
            const inner = this.hostFindings(e, { ...details, redirectsTo: e.hostname });
            if (inner) return inner;
        }
        if (unverified) return unverified;
        const decoded = (() => { try { return punycode.toUnicode(host); } catch { return host; } })();
        if (host.includes('xn--')) return this.result('info', 'Internationalized hostname; shown decoded for inspection', 'domain.idn', { ...details, decoded });
        if (u.protocol === 'http:') return this.result('info', 'Connection is not encrypted', 'url.http', details);
        return this.result('none', 'No findings from local link checks', 'url.checked', details);
    }
    result(level, reason, rule, details) { return { level, reason, rule, details, isSuspicious: ['review', 'block'].includes(level) }; }
    /**
     * ClickFix: a page that tells you to open the Run box, a terminal or File Explorer
     * and paste with the keyboard, behind a fake check or repair. `code` says the page
     * shows a command (a <pre>, <code> or <samp>); documentation shows what it asks you
     * to paste, while ClickFix pages put it on the clipboard unseen.
     */
    analyzePage(text, { code = false } = {}) {
        if (code) return null;
        const t = String(text).slice(0, 200000);
        // Spaces and quotes between the parts of a key chord: Windows Button "⊞" + R.
        const gap = '[\\s"\'“”‘’]*';
        const win = `(?:\\bwin(?:dows)?\\b(?:\\s+(?:logo\\s+)?(?:key|button))?(?:${gap}⊞)?|⊞(?:${gap}win(?:dows)?\\b)?)`;
        const cmd = `(?:\\b(?:ctrl|control|command|cmd)\\b|⌘)(?:${gap}⌘)?`;
        const lure = /captcha|not\s+a\s+robot|verify\s+(?:that\s+)?you(?:\s+are|['’]re)?\s+(?:a\s+)?human|human\s+verification|verification\s+(?:id|code|steps?|window|required|failed)|prove\s+(?:that\s+)?you(?:\s+are|['’]re)?\s+(?:a\s+)?human|\bfix(?:es|ed)?\b|\berror\b|cannot\s+be\s+displayed|failed\s+to\s+load|to\s+access\s+the\s+(?:shared\s+)?(?:file|document)/i;
        if (!lure.test(t)) return null;
        const opener = new RegExp(`${win}${gap}(?:\\+|and(?:\\s+press)?)${gap}[rx]\\b|\\brun\\s+(?:dialog|box|window)\\b|\\balt\\s*\\+\\s*f2\\b|\\bfile\\s+explorer\\b|\\bctrl\\s*\\+\\s*alt\\s*\\+\\s*t\\b|${cmd}\\s*\\+\\s*space\\b|\\b(?:terminal|powershell|command\\s+prompt|konsole|shell)\\b`, 'gi');
        const paste = new RegExp(`${cmd}\\s*(?:\\+\\s*(?:shift\\s*\\+\\s*)?|and\\s+)v\\b|\\bshift\\s*\\+\\s*insert\\b`, 'gi');
        // The instruction to open something and the paste chord, close together: steps, not a list of shortcuts.
        const at = re => [...t.matchAll(re)].map(m => [m.index, m.index + m[0].length]);
        const opens = at(opener), pastes = at(paste);
        for (let i = 0, j = 0; i < opens.length && j < pastes.length;) {
            const [o, oEnd] = opens[i], [p, pEnd] = pastes[j];
            if (Math.abs(o - p) <= 300) {
                const evidence = t.slice(Math.min(o, p), Math.max(oEnd, pEnd)).replace(/\s+/g, ' ').trim();
                return this.result('review', 'This page asks you to open the Run box or a terminal and paste something it does not show you. A web page cannot check that you are human this way. Pages that ask for this put a command on your clipboard, and pasting it runs that command on your computer. Do not paste or press Enter.', 'page.clickfix', { evidence });
            }
            if (o < p) i++; else j++;
        }
        return null;
    }
}
function decodeURIComponentSafe(value) { try { return decodeURIComponent(value); } catch { return value; } }
module.exports = LinkDetector;
if (typeof globalThis !== 'undefined') globalThis.BigmanLinkDetector = LinkDetector;
