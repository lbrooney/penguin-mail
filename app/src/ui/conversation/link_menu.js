(function () {
  var askLink = function (hit, x, y) {
    var handler = window.webkit && window.webkit.messageHandlers &&
      window.webkit.messageHandlers.mailrsLinkMenu;
    if (!handler) return false;
    handler.postMessage(JSON.stringify({
      load: document.documentElement.getAttribute('data-load') || '',
      href: hit.href,
      messageId: hit.messageId || null,
      x: Math.round(x),
      y: Math.round(y)
    }));
    return true;
  };
  var rangeNonEmpty = function (ranges) {
    return Boolean(
      ranges && ranges.length &&
      (ranges[0].startContainer !== ranges[0].endContainer ||
       ranges[0].startOffset !== ranges[0].endOffset)
    );
  };
  var hasSelection = function (path) {
    var sel = window.getSelection && window.getSelection();
    if (sel && (String(sel) || sel.type === 'Range' || sel.isCollapsed === false)) return true;
    if (!path) return false;
    for (var i = 0; i < path.length; i++) {
      var node = path[i];
      if (!(node instanceof ShadowRoot)) continue;
      if (node.getSelection && String(node.getSelection())) return true;
      if (sel && typeof sel.getComposedRanges === 'function') {
        try {
          if (rangeNonEmpty(sel.getComposedRanges({ shadowRoots: [node] }))) return true;
        } catch (_) {}
        try {
          if (rangeNonEmpty(sel.getComposedRanges(node))) return true;
        } catch (_) {}
      }
    }
    return false;
  };
  var isMessageBody = function (node) {
    return node instanceof Element && node.getRootNode() === document &&
      node.classList.contains('body');
  };
  var resolveHit = function (anchor, bodyHost) {
    if (!anchor || !bodyHost) return null;
    var article = bodyHost.closest && bodyHost.closest('.message');
    if (article && article.classList.contains('collapsed')) return null;
    var href = (anchor.getAttribute && anchor.getAttribute('href') || '').trim();
    if (!/^(https?:|mailto:)/i.test(href)) return null;
    var messageId = article && article.id && article.id.indexOf('m-') === 0
      ? article.id.substring(2)
      : null;
    return { anchor: anchor, href: href, messageId: messageId };
  };
  var bodyLinkIn = function (path) {
    var anchor = null;
    for (var i = 0; i < path.length; i++) {
      var node = path[i];
      if (!anchor && node instanceof HTMLAnchorElement && node.hasAttribute('href')) {
        anchor = node;
      }
      if (isMessageBody(node)) return resolveHit(anchor, node);
    }
    return null;
  };
  var focusedBodyLink = function () {
    var el = document.activeElement;
    var bodyHost = null;
    while (el) {
      if (isMessageBody(el)) bodyHost = el;
      if (el.shadowRoot && el.shadowRoot.activeElement) {
        el = el.shadowRoot.activeElement;
      } else {
        break;
      }
    }
    if (!el || !el.closest) return null;
    var anchor = el.closest('a[href]');
    if (!anchor) return null;
    if (!bodyHost) {
      var body = anchor.closest && anchor.closest('.body');
      bodyHost = body && isMessageBody(body) ? body : null;
    }
    return resolveHit(anchor, bodyHost);
  };
  var clamp = function (value, max) {
    return Math.max(0, Math.min(value, max));
  };
  var clearSelection = function (path) {
    var sel = window.getSelection && window.getSelection();
    if (sel && sel.removeAllRanges) sel.removeAllRanges();
    if (!path) return;
    for (var i = 0; i < path.length; i++) {
      var node = path[i];
      if (node instanceof ShadowRoot && node.getSelection) {
        var shadowSel = node.getSelection();
        if (shadowSel && shadowSel.removeAllRanges) shadowSel.removeAllRanges();
      }
    }
  };
  // WebKit on macOS selects the word or link under the pointer between
  // mousedown and contextmenu. Remember whether text was already selected
  // when the button went down so a right-click's own selection does not
  // hide our menu.
  var selectedAtPress = null;
  document.addEventListener('mousedown', function (event) {
    var menuPress = event.button === 2 || (event.button === 0 && event.ctrlKey);
    selectedAtPress = menuPress ? hasSelection(event.composedPath()) : null;
  }, true);
  document.addEventListener('keydown', function () { selectedAtPress = null; }, true);
  window.addEventListener('blur', function () { selectedAtPress = null; });
  window.mailrsHasSelection = function (path) {
    var before = selectedAtPress;
    selectedAtPress = null;
    if (!hasSelection(path)) return false;
    if (before !== false) return true;
    clearSelection(path);
    return false;
  };
  window.mailrsLinkMenuContext = function (event, path) {
    var hit = bodyLinkIn(path || event.composedPath());
    return Boolean(hit && askLink(hit, event.clientX, event.clientY));
  };
  window.mailrsLinkMenuKey = function () {
    var hit = focusedBodyLink();
    if (!hit) return false;
    var box = hit.anchor.getBoundingClientRect();
    if (box.width === 0 && box.height === 0) return false;
    var offscreen = box.top < 0 || box.left < 0 ||
      box.bottom > window.innerHeight || box.right > window.innerWidth;
    if (offscreen && hit.anchor.scrollIntoView) {
      hit.anchor.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      box = hit.anchor.getBoundingClientRect();
    }
    var x = clamp(box.left, window.innerWidth || box.left);
    var y = clamp(box.bottom + 2, window.innerHeight || (box.bottom + 2));
    return askLink(hit, x, y);
  };
})()
