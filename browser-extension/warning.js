(async () => {
    const el = id => document.getElementById(id);
    el('back').onclick = () => window.close();
    const id = new URL(location.href).searchParams.get('id');
    const record = (await chrome.storage.session.get(id || ''))[id];
    if (!record || Date.now() - record.created > 600000) { el('status').textContent = 'This warning expired. Recheck the original link.'; return; }
    const u = new URL(record.url);
    if (!['http:', 'https:'].includes(u.protocol)) return;
    el('reason').textContent = record.reason; el('url').textContent = u.href;
    // A warning that replaced a page goes back to the page it came from instead of closing the tab.
    let back = null;
    try { back = record.back && new URL(record.back); } catch { back = null; }
    if (back && ['http:', 'https:'].includes(back.protocol)) {
        el('back').textContent = record.rule === 'ad.landing-mismatch' ? 'Back to search results' : 'Back to the page with the link';
        el('back').onclick = async () => { await chrome.storage.session.remove(id); location.replace(back.href); };
    }
    el('continue').disabled = false;
    el('continue').onclick = async () => { await chrome.storage.session.remove(id); location.replace(u.href); };
    if (record.rule !== 'list.match') {
        el('exception').disabled = false;
        el('exception').onclick = async () => {
            const { exceptions = {} } = await chrome.storage.local.get('exceptions');
            exceptions[u.hostname] = Date.now() + 3600000;
            await chrome.storage.local.set({ exceptions }); await chrome.storage.session.remove(id); location.replace(u.href);
        };
    }
})();
