window.addEventListener('keydown', event => {
  if (!event.isTrusted || event.repeat || event.isComposing || event.defaultPrevented || !window.chrome?.webview) return;
  const shortcut = event.ctrlKey && !event.altKey && !event.shiftKey && event.code === 'KeyL';
  const target = event.composedPath()[0];
  const interactive = !(target instanceof HTMLElement) || target.isContentEditable ||
    !!target.closest('input, textarea, select, button, summary, audio, video, [role], [tabindex]');
  const space = event.code === 'Space' && !event.ctrlKey && !event.altKey &&
    !event.metaKey && !event.shiftKey && !interactive;
  if (shortcut || space) {
    event.preventDefault();
    window.chrome.webview.postMessage('focus-field');
  }
});

if (window === window.top) {
  let timer;
  let previous;
  window.addEventListener('scroll', () => {
    if (timer !== undefined) return;
    timer = setTimeout(() => {
      timer = undefined;
      const y = Math.max(0, Math.round(window.scrollY));
      if (y !== previous) {
        window.chrome?.webview?.postMessage('scroll:' + y);
        previous = y;
      }
    }, 75);
  }, {passive: true});
}
if (window === window.top) {
  let edited = false;
  let markers;
  let numbered = [];
  document.addEventListener('input', event => {
    const target = event.composedPath()[0];
    if (event.isTrusted && target instanceof HTMLElement &&
        (target.isContentEditable || target.matches('input:not([type=hidden]), textarea, select'))) {
      edited = true;
    }
  }, true);

  const hide = () => {
    markers?.remove();
    markers = undefined;
    numbered = [];
  };
  window.addEventListener('pointerdown', hide, {passive: true});
  window.addEventListener('scroll', hide, {passive: true});
  const show = () => {
    hide();
    markers = document.createElement('div');
    markers.setAttribute('aria-hidden', 'true');
    markers.dataset.sorynHints = '';
    markers.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483647';
    for (const link of document.querySelectorAll('a[href]')) {
      if (!['http:', 'https:', 'file:'].includes(link.protocol)) continue;
      const rect = link.getBoundingClientRect();
      if (rect.height < 1 || rect.width < 1 || rect.right <= 0 ||
          rect.bottom <= 0 || rect.left >= innerWidth || rect.top >= innerHeight) continue;
      const x = Math.max(0, rect.left);
      const y = Math.max(0, rect.top);
      const hit = document.elementFromPoint(Math.min(innerWidth - 1, x + 1), Math.min(innerHeight - 1, y + 1));
      if (!hit || !link.contains(hit)) continue;
      const label = document.createElement('span');
      numbered.push(link);
      label.textContent = String(numbered.length);
      label.style.cssText = 'position:absolute;font:bold 12px system-ui;color:#172131;background:#ffe282;border:1px solid #644f1a;border-radius:4px;padding:1px 4px;box-shadow:0 1px 2px #0005';
      label.style.left = x + 'px';
      label.style.top = y + 'px';
      markers.append(label);
      if (numbered.length === 30) break;
    }
    if (numbered.length) document.documentElement.append(markers);
  };

  window.sorynAccess = action => {
    if (action === 'safe-to-leave') {
      return !edited && ![...document.querySelectorAll('audio,video')].some(media => !media.paused && !media.ended);
    }
    if (action === 'show') show();
    else if (action === 'hide') hide();
    else if (typeof action === 'number') {
      const link = numbered[action - 1];
      hide();
      if (link?.isConnected) link.click();
    }
  };
}