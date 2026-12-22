/* Beats — Lightweight Vanilla JS (zero dependencies)
   Handles interactive theme-adaptive screenshot switcher, codec filter,
   lightbox preview, smooth scroll reveals, and live GitHub Releases hydration. */

(() => {
  "use strict";

  const REPO = "GreenDiary/Beats";
  const FALLBACK_VERSION = "1.5.12";

  const VIEWS = {
    home: {
      src: "screenshots/home.png",
      title: "Home Dashboard",
      desc: "Quick-mix shortcuts, horizontal starter playlists, Discovery Mix autoplay, and adaptive cover-art glow.",
      glow: "94, 48, 140"
    },
    songs: {
      src: "screenshots/songs.png",
      title: "Virtualized Songs Library",
      desc: "Scroll 1,200+ lossless & hi-res tracks effortlessly with instant filtering, LOSSLESS/HI-RES badges, and reactive green bars.",
      glow: "118, 42, 46"
    },
    queue: {
      src: "screenshots/home-queue.png",
      title: "Live Queue Drawer & Adaptive Glow",
      desc: "Collapsed icon sidebar paired with the live 52-track Queue drawer and real-time cover-art cross-fade background.",
      glow: "88, 52, 134"
    },
    nowplaying: {
      src: "screenshots/now-playing.png",
      title: "Now Playing · Signal Analyzer & Synced Lyrics",
      desc: "Live L/R meters, EBU R128 LUFS & DR telemetry, Hi-Res Lossless badge, and click-to-seek synced lyrics.",
      glow: "84, 50, 128"
    },
    equalizer: {
      src: "screenshots/equalizer.png",
      title: "10-Band Parametric Equalizer",
      desc: "RBJ biquad parametric EQ with live response curve, 14 built-in presets, preamp, bass boost, and custom profiles.",
      glow: "84, 50, 128"
    },
    audio: {
      src: "screenshots/audio-settings.png",
      title: "WASAPI Exclusive & Audio Settings",
      desc: "Bit-perfect DAC output toggle, gapless playback, crossfade, loudness leveling, soft limiter, and stereo controls.",
      glow: "84, 50, 128"
    },
    fullscreen: {
      src: "screenshots/fullscreen.png",
      title: "Immersive Fullscreen (F11)",
      desc: "Zero-jitter borderless fullscreen experience with real-time synced lyrics and loudness telemetry.",
      glow: "84, 50, 128"
    }
  };

  // 1. Interactive Hero Showcase + Dynamic Ambient Glow
  const heroPanel = document.getElementById("hero-panel");
  const stageImg = document.getElementById("stage-img");
  const stageTitle = document.getElementById("stage-title");
  const stageDesc = document.getElementById("stage-desc");
  const stageTabs = document.querySelectorAll(".stage-tab");

  stageTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const key = tab.dataset.view;
      const view = VIEWS[key];
      if (!view || !stageImg) return;

      stageTabs.forEach((t) => {
        t.classList.toggle("active", t === tab);
        t.setAttribute("aria-selected", String(t === tab));
      });

      stageImg.style.opacity = "0.25";
      window.setTimeout(() => {
        stageImg.src = view.src;
        stageImg.alt = `Beats — ${view.title}`;
        if (stageTitle) stageTitle.textContent = view.title;
        if (stageDesc) stageDesc.textContent = view.desc;
        if (heroPanel) heroPanel.style.setProperty("--glow-rgb", view.glow);
        stageImg.style.opacity = "1";
      }, 110);
    });
  });

  // 2. Interactive Codec Filter Pills
  const filterPills = document.querySelectorAll(".filter-pills .pill");
  const codecCards = document.querySelectorAll(".codec-card");

  filterPills.forEach((pill) => {
    pill.addEventListener("click", () => {
      const cat = pill.dataset.filter;
      filterPills.forEach((p) => p.classList.toggle("active", p === pill));
      codecCards.forEach((card) => {
        const show = cat === "all" || card.dataset.cat === cat;
        card.classList.toggle("hidden", !show);
      });
    });
  });

  // 3. Screenshot Lightbox
  const lightbox = document.getElementById("lightbox");
  const lbImg = document.getElementById("lightbox-img");
  const lbCap = document.getElementById("lightbox-caption");

  document.querySelectorAll(".gallery-card").forEach((card) => {
    card.addEventListener("click", () => {
      const img = card.querySelector("img");
      const h3 = card.querySelector("h3");
      const p = card.querySelector("p");
      if (!lightbox || !lbImg || !img) return;
      lbImg.src = img.src;
      lbImg.alt = img.alt;
      if (lbCap) lbCap.textContent = `${h3 ? h3.textContent : ""} — ${p ? p.textContent : ""}`;
      lightbox.classList.add("open");
    });
  });

  if (lightbox) {
    lightbox.addEventListener("click", () => lightbox.classList.remove("open"));
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") lightbox.classList.remove("open");
    });
  }

  // 4. Lightweight GPU Scroll Reveal
  if ("IntersectionObserver" in window) {
    const io = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("in");
            io.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.08, rootMargin: "0px 0px -30px 0px" }
    );
    document.querySelectorAll(".reveal").forEach((el) => io.observe(el));
  } else {
    document.querySelectorAll(".reveal").forEach((el) => el.classList.add("in"));
  }

  // 5. Auto-hydrate latest GitHub Release version, download links & exact file sizes
  const formatMB = (bytes) => `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

  fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json" }
  })
    .then((res) => (res.ok ? res.json() : null))
    .then((data) => {
      if (!data || !data.tag_name) return;
      const ver = data.tag_name;
      document.querySelectorAll("[data-version]").forEach((el) => {
        el.textContent = ver;
      });

      const assets = Array.isArray(data.assets) ? data.assets : [];
      const setup = assets.find((a) => /setup-x64\.exe$/i.test(a.name));
      const portableExe = assets.find((a) => /portable-x64\.exe$/i.test(a.name));
      const portableZip = assets.find((a) => /portable-x64\.zip$/i.test(a.name));

      const applyAsset = (idPrefix, asset) => {
        if (!asset) return;
        const link = document.getElementById(`${idPrefix}-btn`);
        const name = document.getElementById(`${idPrefix}-name`);
        const size = document.getElementById(`${idPrefix}-size`);
        if (link) link.href = asset.browser_download_url;
        if (name) name.textContent = asset.name;
        if (size && asset.size) size.textContent = `${formatMB(asset.size)} · Windows 11 x64`;
      };

      applyAsset("dl-setup", setup);
      applyAsset("dl-portable", portableExe);
      applyAsset("dl-zip", portableZip);

      if (portableExe && portableExe.size) {
        const sizeMetric = document.getElementById("metric-size");
        if (sizeMetric) sizeMetric.textContent = `~${Math.round(portableExe.size / (1024 * 1024))} MB`;
      }
      if (setup) {
        const heroDl = document.getElementById("hero-dl-btn");
        if (heroDl) heroDl.href = setup.browser_download_url;
      }
    })
    .catch(() => {
      // Graceful fallback: static v1.5.12 links remain active
      document.querySelectorAll("[data-version]").forEach((el) => {
        if (!el.textContent.trim()) el.textContent = `v${FALLBACK_VERSION}`;
      });
    });
})();
