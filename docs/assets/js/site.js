// Small enhancements for the website. Every part is optional: without
// JavaScript the pages still show all their content and links.
(function () {
  var root = document.documentElement;
  var isMac = /mac|iphone|ipad/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "");

  // Theme: follows the system until the visitor picks one with the button.
  var toggle = document.querySelector("[data-theme-toggle]");
  if (toggle) {
    toggle.addEventListener("click", function () {
      var current = root.getAttribute("data-theme") ||
        (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
      var next = current === "dark" ? "light" : "dark";
      root.setAttribute("data-theme", next);
      try { localStorage.setItem("pf-theme", next); } catch (e) {}
    });
  }

  // Mobile menu
  var menuButton = document.querySelector("[data-menu-toggle]");
  var menu = document.getElementById("nav-links");
  if (menuButton && menu) {
    menuButton.addEventListener("click", function () {
      var open = menu.classList.toggle("open");
      menuButton.setAttribute("aria-expanded", open ? "true" : "false");
    });
    menu.addEventListener("click", function (e) {
      if (e.target.closest("a")) { menu.classList.remove("open"); menuButton.setAttribute("aria-expanded", "false"); }
    });
  }

  document.querySelectorAll("[data-mod-key]").forEach(function (k) { k.textContent = isMac ? "⌘" : "Ctrl"; });

  // Screenshot tabs (WAI-ARIA tabs pattern: arrows, Home and End move).
  document.querySelectorAll("[data-tabs]").forEach(function (box) {
    var tabs = Array.prototype.slice.call(box.querySelectorAll('[role="tab"]'));
    function select(tab, focus) {
      tabs.forEach(function (t) {
        var on = t === tab;
        t.setAttribute("aria-selected", on ? "true" : "false");
        t.tabIndex = on ? 0 : -1;
        var panel = document.getElementById(t.getAttribute("aria-controls"));
        if (!panel) return;
        if (on) {
          panel.removeAttribute("data-inactive");
          panel.classList.remove("entering"); void panel.offsetWidth; panel.classList.add("entering");
        } else {
          panel.setAttribute("data-inactive", "");
        }
      });
      if (focus) tab.focus();
    }
    tabs.forEach(function (tab, i) {
      tab.addEventListener("click", function () { select(tab, false); });
      tab.addEventListener("keydown", function (e) {
        var to = null;
        if (e.key === "ArrowRight") to = tabs[(i + 1) % tabs.length];
        else if (e.key === "ArrowLeft") to = tabs[(i - 1 + tabs.length) % tabs.length];
        else if (e.key === "Home") to = tabs[0];
        else if (e.key === "End") to = tabs[tabs.length - 1];
        if (to) { e.preventDefault(); select(to, true); }
      });
    });
  });

  // "On this page" list on guide pages, built from the article's headings.
  var toc = document.querySelector("[data-toc]");
  if (toc) {
    var heads = Array.prototype.slice.call(document.querySelectorAll(".prose h2[id]"));
    var list = toc.querySelector(".toc-list");
    if (heads.length >= 3 && list) {
      heads.forEach(function (h) {
        var li = document.createElement("li");
        var a = document.createElement("a");
        a.href = "#" + h.id;
        a.textContent = h.textContent;
        li.appendChild(a);
        list.appendChild(li);
      });
      toc.hidden = false;
      if ("IntersectionObserver" in window) {
        var links = list.querySelectorAll("a");
        var io = new IntersectionObserver(function (entries) {
          entries.forEach(function (en) {
            if (!en.isIntersecting) return;
            links.forEach(function (l) { l.classList.toggle("active", l.getAttribute("href") === "#" + en.target.id); });
          });
        }, { rootMargin: "-80px 0px -70% 0px" });
        heads.forEach(function (h) { io.observe(h); });
      }
    }
  }

  // Features page filter
  var filter = document.querySelector("[data-filter]");
  if (filter) {
    var input = filter.querySelector("input");
    var count = filter.querySelector("[data-filter-count]");
    var empty = document.querySelector("[data-filter-empty]");
    var items = Array.prototype.slice.call(document.querySelectorAll("[data-filter-text]"));
    filter.hidden = false;
    var run = function () {
      var words = input.value.toLowerCase().trim().split(/\s+/).filter(Boolean);
      var shown = 0;
      items.forEach(function (el) {
        var text = el.getAttribute("data-filter-text").toLowerCase();
        var ok = words.every(function (w) { return text.indexOf(w) !== -1; });
        var box = el.closest("li") || el;
        if (ok) { box.removeAttribute("data-filter-hidden"); shown++; } else { box.setAttribute("data-filter-hidden", ""); }
      });
      document.querySelectorAll(".task-group, .feature-group").forEach(function (g) {
        var any = g.querySelector("[data-filter-text]") && Array.prototype.some.call(
          g.querySelectorAll("[data-filter-text]"),
          function (el) { return !(el.closest("li") || el).hasAttribute("data-filter-hidden"); });
        if (g.querySelector("[data-filter-text]")) {
          if (any || !words.length) g.removeAttribute("data-filter-hidden"); else g.setAttribute("data-filter-hidden", "");
        }
      });
      if (count) count.textContent = words.length ? shown + (shown === 1 ? " match" : " matches") : "";
      if (empty) empty.hidden = !(words.length && shown === 0);
    };
    input.addEventListener("input", run);
    var q = new URLSearchParams(location.search).get("q");
    if (q) { input.value = q; run(); }
  }

  // Quick search (Ctrl+K, Cmd+K or /)
  var dialog = document.getElementById("search-dialog");
  var indexEl = document.getElementById("search-index");
  if (!dialog || !indexEl || typeof dialog.showModal !== "function") {
    document.querySelectorAll("[data-search-open]").forEach(function (b) { b.hidden = true; });
    return;
  }
  var index = [];
  try { index = JSON.parse(indexEl.textContent); } catch (e) {}
  var sInput = document.getElementById("search-input");
  var results = document.getElementById("search-results");
  var active = 0;
  var shownItems = [];

  function score(item, words) {
    var t = item.t.toLowerCase(), all = (item.t + " " + item.s + " " + item.k).toLowerCase(), s = 0;
    for (var i = 0; i < words.length; i++) {
      var w = words[i];
      if (all.indexOf(w) === -1) return -1;
      if (t.indexOf(w) === 0) s += 6; else if (t.indexOf(w) !== -1) s += 4; else s += 1;
    }
    return s;
  }
  function render() {
    var words = sInput.value.toLowerCase().trim().split(/\s+/).filter(Boolean);
    shownItems = words.length
      ? index.map(function (it) { return { it: it, s: score(it, words) }; })
          .filter(function (x) { return x.s >= 0; })
          .sort(function (a, b) { return b.s - a.s; })
          .slice(0, 8).map(function (x) { return x.it; })
      : index.slice(0, 8);
    results.innerHTML = "";
    if (!shownItems.length) {
      var li = document.createElement("li");
      li.className = "empty";
      li.textContent = "Nothing found. Try another word, or see all features.";
      results.appendChild(li);
    }
    shownItems.forEach(function (it, i) {
      var li = document.createElement("li");
      li.setAttribute("role", "option");
      li.id = "search-opt-" + i;
      var a = document.createElement("a");
      a.href = it.u;
      var g = document.createElement("small"); g.textContent = it.g;
      var b = document.createElement("strong"); b.textContent = it.t;
      var s = document.createElement("span"); s.textContent = it.s;
      a.appendChild(g); a.appendChild(b); a.appendChild(s);
      li.appendChild(a);
      results.appendChild(li);
    });
    active = 0;
    mark();
  }
  function mark() {
    Array.prototype.forEach.call(results.querySelectorAll('[role="option"]'), function (li, i) {
      li.setAttribute("aria-selected", i === active ? "true" : "false");
      if (i === active) { sInput.setAttribute("aria-activedescendant", li.id); li.scrollIntoView({ block: "nearest" }); }
    });
  }
  function open() {
    if (dialog.open) return;
    sInput.value = "";
    render();
    dialog.showModal();
    sInput.focus();
  }
  document.querySelectorAll("[data-search-open]").forEach(function (b) { b.addEventListener("click", open); });
  document.addEventListener("keydown", function (e) {
    var typing = /input|textarea|select/i.test((e.target && e.target.tagName) || "") || (e.target && e.target.isContentEditable);
    if ((e.key === "k" || e.key === "K") && (e.metaKey || e.ctrlKey)) { e.preventDefault(); open(); }
    else if (e.key === "/" && !typing && !dialog.open) { e.preventDefault(); open(); }
    else if (e.key === "Escape" && dialog.open) { e.preventDefault(); dialog.close(); }
  });
  sInput.addEventListener("input", render);
  sInput.addEventListener("keydown", function (e) {
    if (e.key === "ArrowDown") { e.preventDefault(); active = Math.min(active + 1, shownItems.length - 1); mark(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); active = Math.max(active - 1, 0); mark(); }
    else if (e.key === "Enter") {
      e.preventDefault();
      var it = shownItems[active];
      if (it) { dialog.close(); location.href = it.u; }
    }
  });
  dialog.addEventListener("click", function (e) { if (e.target === dialog) dialog.close(); });
})();
