// Points every download button at the matching file of the latest GitHub
// release, shows the version and file sizes, and highlights the visitor's
// operating system. Without JavaScript, or before the first release, the
// buttons keep linking to the releases page.
(function () {
  var repo = document.querySelector('meta[name="pe-repo"]');
  repo = repo ? repo.content : null;
  if (!repo) return;

  function detectOs() {
    var p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    var ua = navigator.userAgent || "";
    if (/win/i.test(p) || /windows/i.test(ua)) return "windows";
    if (/mac/i.test(p) || /mac os x/i.test(ua)) return /iphone|ipad/i.test(ua) ? null : "macos";
    if (/linux|x11/i.test(p) || /linux/i.test(ua)) return /android/i.test(ua) ? null : "linux";
    return null;
  }

  var os = detectOs();
  if (os) {
    document.querySelectorAll('[data-os="' + os + '"]').forEach(function (el) { el.classList.add("detected"); });
  }

  function size(bytes) {
    return (bytes / 1048576).toFixed(1) + " MB";
  }

  fetch("https://api.github.com/repos/" + repo + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (release) {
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
          hero.textContent = "Download for " + { windows: "Windows", macos: "macOS", linux: "Linux" }[os];
        }
      }
    })
    .catch(function () { /* keep the releases-page links */ });
})();
