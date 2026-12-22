// A corpus of links and page texts written the way real pages build them. The
// extension runs on every page, so the legitimate cases matter as much as the
// deceptions: a warning on an ordinary page costs more trust than a miss gains.
const LinkDetector = require('../link-detector');
const d = new LinkDetector();
const GMAIL = 'https://mail.google.com/mail/u/0/#inbox';
const OUTLOOK = 'https://outlook.live.com/mail/0/inbox';
const OUTLOOK_WORK = 'https://outlook.office.com/mail/inbox';
const PAGE = 'https://news.example.org/today';
const href = text => new URL(text).href;

// [link text, href, page the link is on]
const legitimate = {
    'mail and search providers route links through their own redirects': [
        ['https://example.org/report', 'https://www.google.com/url?q=https://example.org/report&sa=D&source=editors&ust=1700000000000000&usg=AOvVaw0', GMAIL],
        ['https://example.org/', 'https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.org%2F&data=05%7C01%7C&sdata=abc&reserved=0', OUTLOOK],
        ['https://example.org/', 'https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.org%2F&data=05%7C02%7C&reserved=0', OUTLOOK_WORK],
        ['https://example.org/article', 'https://l.facebook.com/l.php?u=https%3A%2F%2Fexample.org%2Farticle&h=AT0abc', 'https://www.facebook.com/'],
        ['https://example.org/', 'https://www.youtube.com/redirect?event=video_description&redir_token=QUFF&q=https%3A%2F%2Fexample.org%2F&v=x', 'https://www.youtube.com/watch?v=x'],
        ['https://www.example.org › docs', 'https://r.search.yahoo.com/_ylt=Awr/RV=2/RE=1/RO=10/RU=https%3a%2f%2fwww.example.org%2fdocs/RK=2/RS=abc-', 'https://search.yahoo.com/search?p=example'],
        ['bit.ly/3xYz12', 'https://bit.ly/3xYz12', PAGE],
    ],
    'short links and newsletter trackers are checked where they land, not warned about': [
        ['https://example.org/some/pa…', 'https://t.co/AbCdEf1234', 'https://x.com/someone/status/1'],
        ['www.example.org', 'https://example.us1.list-manage.com/track/click?u=abc&id=def&e=ghi', GMAIL],
        ['https://example.org/page', 'https://urldefense.com/v3/__https://example.org/page__;!!ABC!def$', OUTLOOK_WORK],
        ['example.org/guide', 'https://u123.ct.sendgrid.net/ls/click?upn=abc-2Bdef', GMAIL],
    ],
    'a company links to its own other domains': [
        ['x.com/bigman', 'https://twitter.com/bigman', PAGE],
        ['amazon.com', 'https://www.amazon.co.uk/', PAGE],
        ['https://www.google.com/maps', 'https://maps.google.de/', PAGE],
        ['meta.com', 'https://www.facebook.com/', PAGE],
        ['https://login.microsoftonline.com', 'https://login.live.com/', PAGE],
        ['https://steamcommunity.com/id/x', 'https://store.steampowered.com/', PAGE],
    ],
    'internationalized domain names used for what they are': [
        ['', 'https://bücher.de/', PAGE],
        ['münchen.de', href('https://www.münchen.de/'), PAGE],
        ['яндекс.рф', href('https://яндекс.рф/'), PAGE],
        ['', href('https://例え.jp/'), PAGE],
        ['', href('https://δοκιμή.gr/'), PAGE],
        ['', href('https://abcの例.jp/'), PAGE],
        ['', href('https://café.example.fr/'), PAGE],
    ],
    'a bare domain as text, and the link to another part of the same site': [
        ['github.com', 'https://docs.github.com/en', PAGE],
        ['www.example.co.uk', 'https://shop.example.co.uk/', PAGE],
        ['docs.python.org', 'https://www.python.org/downloads/', PAGE],
        ['Example.org.', 'https://www.example.org/', PAGE],
    ],
    'a file name is not a site': [
        ['install.sh', 'https://example.org/install.sh', PAGE],
        ['Download report.zip', 'https://files.example.org/r/report.zip', PAGE],
        ['README.md', 'https://github.com/owner/repo/blob/main/README.md', PAGE],
        ['setup.exe', 'https://downloads.example.org/setup.exe', PAGE],
        ['main.py', 'https://github.com/owner/repo/blob/main/src/main.py', PAGE],
    ],
    'a headline that mentions a site is not an address': [
        ['Amazon.com reports record holiday sales', 'https://news.example.org/2026/amazon-sales', PAGE],
        ['Show HN: Tiny.dev – a small editor', 'https://github.com/someone/tiny', 'https://news.ycombinator.com/'],
        ['Booking.com fined in Spain over hotel contracts', 'https://www.reuters.com/business/booking', PAGE],
    ],
    'identity providers and sign-in pages': [
        ['Sign in with Microsoft', 'https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=x&redirect_uri=https%3A%2F%2Fapp.example.com%2Fcb', 'https://app.example.com/login'],
        ['Sign in with Google', 'https://accounts.google.com/o/oauth2/v2/auth?client_id=x&redirect_uri=https://app.example.com/cb&response_type=code', 'https://app.example.com/login'],
        ['Continue with Apple', 'https://appleid.apple.com/auth/authorize?client_id=x&redirect_uri=https%3A%2F%2Fapp.example.com%2Fcb', 'https://app.example.com/login'],
        ['Sign in', 'https://github.com/login?return_to=https%3A%2F%2Fgithub.com%2Fsettings', 'https://github.com/'],
        ['', 'https://example.okta.com/app/x/sso/saml', 'https://example.okta.com/'],
        ['', 'https://gemini.google.com/app', 'https://gemini.google.com/app'],
    ],
    'a protected name used by a project or the company itself, not imitating its address': [
        ['', 'https://gitlab.gnome.org/GNOME/gtk', 'https://gitlab.gnome.org/GNOME/gtk'],
        ['', 'https://gitlab.freedesktop.org/mesa/mesa', PAGE],
        ['', 'https://crypto.stackexchange.com/questions/1', PAGE],
        ['', 'https://apple.stackexchange.com/', PAGE],
        ['', 'https://google.github.io/styleguide/', PAGE],
        ['', 'https://microsoft.github.io/vscode-codicons/', PAGE],
        ['', 'https://discord.js.org/docs', PAGE],
        ['', 'https://www.amazon.in/', PAGE],
        ['', 'https://www.google.co.in/', PAGE],
        ['', 'https://paypal.me/someone', PAGE],
        ['', 'https://python-poetry.org/docs/', PAGE],
        ['', 'https://github.blog/changelog/', PAGE],
        ['', 'https://raw.githubusercontent.com/o/r/main/install.sh', PAGE],
        ['', 'https://gitlab-org.gitlab.io/gitlab-ui/', PAGE],
        ['', 'https://home-office-desks.com/', PAGE],
        ['', 'https://steam-cleaning-pros.com/', PAGE],
        ['', 'https://big-apple-pizza.com/', PAGE],
        ['', 'https://weather-outlook.net/', PAGE],
        ['', 'https://slack.dev/', PAGE],
        // One letter from pypi, brew and crates, and a project each.
        ['', 'https://pypy.org/', PAGE],
        ['', 'https://crate.io/', PAGE],
        ['', 'https://wine-crates.com/', PAGE],
        ['', 'https://cold-brew.com/', PAGE],
        ['', 'https://homebrew-supply.com/', PAGE],
        ['', 'https://npmjs.dev/', PAGE],
        ['', 'https://pypi.tuna.tsinghua.edu.cn/simple', PAGE],
        ['', 'https://files.pythonhosted.org/packages/x.whl', PAGE],
        ['', 'https://registry.npmjs.org/chalk', PAGE],
        ['', 'https://static.crates.io/crates/serde/serde-1.0.0.crate', PAGE],
        ['', 'https://docs.brew.sh/', PAGE],
        ['', 'https://blog.rust-lang.org/', PAGE],
    ],
};

// [link text, href, page, rule]
const deceptive = {
    'the text names one site and the link goes to another': [
        ['https://www.paypal.com/signin', 'https://evil.example/signin', PAGE, 'domain.mismatch'],
        ['paypal.com', 'https://evil.example', PAGE, 'domain.mismatch'],
        ['paypal.com.', 'https://evil.example', PAGE, 'domain.mismatch'],
        ['(www.paypal.com)', 'https://evil.example', PAGE, 'domain.mismatch'],
        ['Sign in at https://www.paypal.com today', 'https://evil.example', PAGE, 'domain.mismatch'],
        // Invisible characters and whitespace the page renders as nothing.
        ['https://www.pay​pal.com', 'https://evil.example', PAGE, 'domain.mismatch'],
        [`${' '.repeat(5000)}https://www.paypal.com`, 'https://evil.example', PAGE, 'domain.mismatch'],
        ['https://www.paypal.com', 'https://t.co/abc', PAGE, 'domain.mismatch'],
        // A download never opens a page that could be checked, whichever site the text names.
        ['https://www.mozilla.org/firefox/', 'https://evil.example/firefox-setup.exe', PAGE, 'domain.mismatch'],
        ['github.com/owner/tool/releases', 'https://files.example.net/d/tool.AppImage', 'https://github.com/owner/tool/issues/1', 'domain.mismatch'],
        // The page's own redirect, carrying a different site than the text names.
        ['https://www.paypal.com/', 'https://www.google.com/url?q=https://evil.example/', GMAIL, 'domain.mismatch'],
        // An address that only carries the named site in a parameter is not that site.
        ['https://www.paypal.com/signin', 'https://evil.example/r?u=https://www.paypal.com/signin', PAGE, 'domain.mismatch'],
        ['https://accounts.google.com', 'https://docs.google.com.evil.example/forms', GMAIL, 'domain.mismatch'],
    ],
    'mixed scripts and punycode': [
        ['', href('https://pаypal.com/'), PAGE, 'domain.confusable'],
        ['', href('https://раураl.com/'), PAGE, 'domain.confusable'],
        ['', href('https://аррӏе.com/'), PAGE, 'domain.confusable'],
        ['', href('https://páypal.com/'), PAGE, 'domain.confusable'],
        ['', href('https://gοοgle.com/'), PAGE, 'domain.confusable'],
        ['', 'https://xn--80ak6aa92e.com/', PAGE, 'domain.confusable'],
        ['', href('https://exаmple.com/'), PAGE, 'domain.mixed-script'],
    ],
    'copies of the sites developers sign in to': [
        ['', 'https://www.npmjs.help/settings/security', PAGE, 'domain.reported'],
        ['', 'https://npnjs.com/login', PAGE, 'domain.reported'],
        ['', 'https://pypj.org/account/login/', PAGE, 'domain.reported'],
        ['', 'https://pypi-mirror.org/', PAGE, 'domain.reported'],
        ['', 'https://github.rustfoundation.dev/login', PAGE, 'domain.reported'],
        ['', 'https://github-scanner.com/', PAGE, 'domain.reported'],
        ['', 'https://brewe.sh/', PAGE, 'domain.reported'],
        ['', 'https://crates-io.dev/', PAGE, 'domain.brand'],
        ['', 'https://npmjs.example/', PAGE, 'domain.brand'],
        ['', 'https://crates.io.example.net/', PAGE, 'domain.brand'],
    ],
    'character substitution and added words': [
        ['', 'https://paypa1.com/', PAGE, 'domain.typo'],
        ['', 'https://rnicrosoft.com/', PAGE, 'domain.typo'],
        ['', 'https://arnazon.com/', PAGE, 'domain.typo'],
        ['', 'https://g00gle.com/', PAGE, 'domain.typo'],
        ['', 'https://micr0s0ft.com/', PAGE, 'domain.typo'],
        ['', 'https://vvellsfargo.com/', PAGE, 'domain.typo'],
        ['', 'https://steamcommunlty.com/', PAGE, 'domain.typo'],
        ['', 'https://paypal-login.com/', PAGE, 'domain.brand'],
        ['', 'https://login-paypal.com/', PAGE, 'domain.brand'],
        ['', 'https://secure-paypal-verify.net/', PAGE, 'domain.brand'],
        ['', 'https://discord-nitro-gift.com/', PAGE, 'domain.brand'],
        ['', 'https://steamcommunity-trade.com/', PAGE, 'domain.brand'],
        ['', 'https://paypal.com.evil.example/', PAGE, 'domain.brand'],
        ['', 'https://www.paypal.com-account.example/', PAGE, 'domain.brand'],
        ['', 'https://login.microsoft.com.evil.example/', PAGE, 'domain.brand'],
        ['', 'https://github.com.evil.example/login', PAGE, 'domain.brand'],
    ],
    'user-info before the real host': [
        ['', 'https://paypal.com@evil.example/', PAGE, 'url.userinfo'],
        ['', 'https://www.paypal.com:443@evil.example/', PAGE, 'url.userinfo'],
        ['https://accounts.google.com/', 'https://accounts.google.com%2F@evil.example/', PAGE, 'url.userinfo'],
    ],
    'open redirects behind a trusted address': [
        ['https://www.google.com/', 'https://www.google.com/url?q=https://evil.example/&sa=D', PAGE, 'url.redirect'],
        ['https://www.paypal.com/signin', 'https://www.paypal.com/redirect?url=https%3A%2F%2Fevil.example%2F', PAGE, 'url.redirect'],
        ['Review your account', 'https://www.google.com/url?q=https://paypa1.com/', GMAIL, 'domain.typo'],
    ],
    'data: and javascript: destinations': [
        ['Open', 'data:text/html;base64,PHNjcmlwdD4=', PAGE, 'url.active'],
        ['Open', "javascript:fetch('//evil.example')", PAGE, 'url.active'],
        ['Open', 'JaVaScRiPt:alert(1)', PAGE, 'url.active'],
        ['Open', 'java\tscript:alert(1)', PAGE, 'url.active'],
    ],
};

describe('legitimate links do not warn', () => {
    for (const [group, cases] of Object.entries(legitimate)) {
        test.each(cases)(`${group}: %s → %s`, (text, url, page) => {
            const r = d.analyzeLink(text, url, undefined, page);
            expect({ rule: r.rule, isSuspicious: r.isSuspicious }).toEqual({ rule: r.rule, isSuspicious: false });
        });
    }
});

describe('deceptive links warn', () => {
    for (const [group, cases] of Object.entries(deceptive)) {
        test.each(cases)(`${group}: %s → %s`, (text, url, page, rule) => {
            const r = d.analyzeLink(text, url, undefined, page);
            expect({ rule: r.rule, isSuspicious: r.isSuspicious }).toEqual({ rule, isSuspicious: true });
        });
    }
});

// Visible page text, and whether the page shows a command (a <pre>, <code> or <samp>).
const pages = {
    legitimate: [
        ['rustup', 'Install Rust. To install Rust, if you are running a Unix such as WSL, Linux or macOS, run the following in your terminal, then follow the on-screen instructions. curl --proto \'=https\' --tlsv1.2 -sSf https://sh.rustup.rs | sh Copy. Verify the installation with rustc --version.', true],
        ['Homebrew', 'Install Homebrew. /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)" Copy to clipboard. Paste that in a macOS Terminal or Linux shell prompt. The script explains what it will do and then pauses before it does it.', true],
        ['Docker', 'Verify that the installation is successful by running the hello-world image. Open a terminal and paste: sudo docker run hello-world. Copy code. Verification of the GPG key fingerprint is recommended.', true],
        ['Stack Overflow answer', 'How do I fix "command not found" error? To fix this error, open your terminal and press Ctrl+V to paste the following command: export PATH="$HOME/.local/bin:$PATH" Copy code', true],
        ['Ubuntu help', 'Press Ctrl+Alt+T to open a terminal. To paste into the terminal, press Ctrl+Shift+V. Verify the checksum of the ISO before you write it to a USB stick: sha256sum ubuntu.iso', true],
        ['Windows support', 'Press the Windows logo key + R, type msconfig, and then press Enter. If you see an error, restart your computer.', false],
        ['keyboard shortcuts', 'Windows keyboard shortcuts. Win+R: open the Run dialog box. Win+E: open File Explorer. Ctrl+C: copy. Ctrl+V: paste. Ctrl+Z: undo. Alt+Tab: switch apps.', false],
        ['Scoop', 'Open a PowerShell terminal (version 5.1 or later) and from the PS C:\\> prompt, run: Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser. Invoke-RestMethod -Uri https://get.scoop.sh | Invoke-Expression', true],
        ['Chocolatey', 'Install Chocolatey for Individual Use. Run Get-ExecutionPolicy in an administrative shell. Now run the following command. Copy Command To Clipboard. Paste the copied text into your shell and press Enter. Wait a few seconds for the command to complete.', true],
        ['captcha login', 'Sign in. Please complete the CAPTCHA to verify you are human. I\'m not a robot. Forgot your password?', false],
        ['npm package', 'express. Fast, unopinionated, minimalist web framework. npm i express Copy. Verified publisher. Weekly downloads 30,000,000.', true],
    ],
    clickfix: [
        ['fake reCAPTCHA', 'I\'m not a robot. reCAPTCHA. Verification Steps 1. Press Windows Button "⊞" + R 2. Press CTRL + V 3. Press Enter', false],
        ['Cloudflare imitation', 'Verify you are human by completing the action below. To better prove you are not a robot, please: Press & hold the Windows Key + R. In the verification window, press Ctrl + V. Press Enter on your keyboard to finish. You will observe and agree: "I am not a robot - reCAPTCHA Verification ID: 2165"', false],
        ['macOS Terminal', 'Verify you are human. To complete verification on macOS: 1. Press Command ⌘ + Space and type Terminal 2. Press Command ⌘ + V to paste 3. Press Return', false],
        ['Win+X PowerShell', 'Human verification failed. Fix: 1. Press Win + X and choose Terminal (Admin) or Windows PowerShell (Admin) 2. Right-click or press Ctrl+V to paste the verification code 3. Press Enter', false],
        ['Linux terminal', 'Verify you are human: press Ctrl+Alt+T to open the terminal, press Ctrl+Shift+V to paste, then press Enter.', false],
        ['fake document error', 'This document cannot be displayed properly. How to fix: Press ⊞ Win + R, then Ctrl + V, then Enter.', false],
        ['hold the Windows key', 'Verification required. Hold the Windows key and press R. Then press Ctrl and V together and press Enter.', false],
        ['GNOME run dialog', 'Verify you are human. Press Alt + F2, then press Ctrl + V and Enter to finish the verification.', false],
        ['File Explorer', 'To access the shared file, follow these steps: 1. Copy the file path below 2. Open File Explorer and select the address bar (Ctrl + L) 3. Paste the file path with Ctrl + V and press Enter', false],
    ],
};

describe('ClickFix', () => {
    test.each(pages.legitimate)('does not warn on %s', (_name, text, code) => {
        expect(d.analyzePage(text, { code })).toBeNull();
    });
    test.each(pages.clickfix)('warns on %s', (_name, text, code) => {
        expect(d.analyzePage(text, { code })?.rule).toBe('page.clickfix');
    });
});
