// Points every download button at the matching file of the latest GitHub
// release, shows the version and file sizes, and highlights the visitor's
// operating system. Without JavaScript, or before the first release, the
// buttons keep linking to the download page or the releases page.
(function () {
  var repo = document.querySelector('meta[name="pe-repo"]');
  repo = repo ? repo.content : null;
  var names = { windows: "Windows", macos: "macOS", linux: "Linux" };

  function detectOs() {
    var p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    var ua = navigator.userAgent || "";
    if (/iphone|ipad|ipod|android/i.test(ua)) return null;
    if (/win/i.test(p) || /windows/i.test(ua)) return "windows";
    if (/mac/i.test(p) || /mac os x/i.test(ua)) return "macos";
    if (/linux|x11|cros/i.test(p) || /linux/i.test(ua)) return "linux";
    return null;
  }

  var os = detectOs();

  // Highlight the visitor's system, put it first, and keep only its install
  // steps open on the download page.
  if (os) {
    document.querySelectorAll('[data-os="' + os + '"]').forEach(function (el) { el.classList.add("detected"); });
    document.querySelectorAll("details[data-install-help]").forEach(function (d) {
      var section = d.closest("[data-os]");
      if (section && section.getAttribute("data-os") !== os) d.open = false;
    });
    // "Download" buttons that lead to the download page jump to this system.
    document.querySelectorAll("a[data-os-download]").forEach(function (a) {
      if (/\/download\/?$/.test(a.getAttribute("href") || "")) a.setAttribute("href", a.getAttribute("href") + "#" + os);
    });
    var hero = document.getElementById("hero-download");
    if (hero) {
      var label = hero.querySelector("span");
      if (label) label.textContent = "Download for " + names[os];
    }
    var other = document.querySelector("[data-other-os]");
    if (other) {
      var hide = other.querySelector('[data-os-link="' + os + '"]');
      var links = Array.prototype.filter.call(other.querySelectorAll("[data-os-link]"), function (l) { return l !== hide; });
      if (links.length === 2) {
        other.innerHTML = "";
        other.appendChild(document.createTextNode("Also for "));
        other.appendChild(links[0]);
        other.appendChild(document.createTextNode(" and "));
        other.appendChild(links[1]);
        other.hidden = false;
      }
    }
  }

  var needsRelease = document.querySelector("[data-asset-suffix], [data-latest-version]");
  if (!repo || !needsRelease) return;

  function size(bytes) {
    return (bytes / 1048576).toFixed(1) + " MB";
  }

  function apply(release) {
    if (!release || !release.assets) {
      document.querySelectorAll("[data-latest-version]").forEach(function (el) {
        el.textContent = "The first release is on its way. Until then, build it from source.";
      });
      return;
    }
    var version = (release.tag_name || "").replace(/^v/, "");
    document.querySelectorAll("[data-latest-version]").forEach(function (el) {
      el.textContent = "Latest release: " + version + " · Windows · macOS · Linux";
    });
    document.querySelectorAll("[data-asset-suffix]").forEach(function (a) {
      var suffix = a.getAttribute("data-asset-suffix");
      var asset = release.assets.find(function (x) { return x.name.slice(-suffix.length) === suffix; });
      if (asset) {
        a.href = asset.browser_download_url;
        a.setAttribute("download", "");
        var s = document.querySelector('[data-size-for="' + suffix + '"]');
        if (s) s.textContent = asset.name + " · " + size(asset.size);
      } else {
        a.classList.add("missing");
        a.title = "Not in the latest release";
      }
    });
    if (os) {
      var hero = document.getElementById("hero-download");
      var primary = document.querySelector('[data-os="' + os + '"] .button.primary[data-asset-suffix]');
      if (hero && primary && !primary.classList.contains("missing")) {
        hero.href = primary.href;
        hero.setAttribute("download", "");
      }
    }
  }

  // The answer is kept for ten minutes, so moving between pages doesn't ask
  // GitHub again (its API allows few requests per visitor).
  var key = "pf-release:" + repo;
  try {
    var cached = JSON.parse(sessionStorage.getItem(key) || "null");
    if (cached && Date.now() - cached.at < 600000) { apply(cached.release); return; }
  } catch (e) {}

  fetch("https://api.github.com/repos/" + repo + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
    .then(function (r) { return r.ok ? r.json() : (r.status === 404 ? {} : null); })
    .then(function (release) {
      if (release === null) return; // rate limited or offline: keep the plain links
      var slim = release.assets ? {
        tag_name: release.tag_name,
        assets: release.assets.map(function (x) { return { name: x.name, size: x.size, browser_download_url: x.browser_download_url }; })
      } : {};
      try { sessionStorage.setItem(key, JSON.stringify({ at: Date.now(), release: slim })); } catch (e) {}
      apply(slim);
    })
    .catch(function () { /* keep the releases-page links */ });
})();
