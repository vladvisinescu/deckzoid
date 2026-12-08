(() => {
    const key = "__deckzoidQuickAccess";
    window[key]?.dispose();

    let panel;
    let state = { active: false, paused: false, canSkip: false, title: "", artist: "" };
    const request = (command) => window.deckzoidPlaybackRequest?.(command);
    const svgNamespace = "http://www.w3.org/2000/svg";
    const playIcon = "M8 5v14l11-7z";
    const pauseIcon = "M7 5h4v14H7zM14 5h4v14h-4z";
    const nextIcon = "M5 5v14l10-7zm12 0h3v14h-3z";

    function makeControls(menu) {
        const doc = menu.ownerDocument;
        const header = menu.firstElementChild;
        const group = doc.createElement("section");
        group.setAttribute("aria-label", "Deckzoid playback");
        group.dataset.deckzoidControls = "";

        const style = doc.createElement("style");
        style.textContent = `
            [data-deckzoid-controls] {
                align-self: flex-start; box-sizing: border-box;
                width: calc(100% - 16px); min-width: 0;
                display: grid; grid-template-columns: minmax(0, 1fr) auto auto;
                align-items: center; gap: 8px; padding: 8px 10px;
                margin: 0 8px 4px; border-radius: 8px;
                color: #e7f2f2; background: #19333a; font-size: 13px;
            }
            [data-deckzoid-controls] .deckzoid-track-details { min-width: 0; }
            [data-deckzoid-controls] .deckzoid-track-details div {
                min-width: 0; white-space: nowrap; overflow: hidden;
                text-overflow: ellipsis;
            }
            [data-deckzoid-controls] .deckzoid-track-title {
                font-weight: 600; font-size: 14px; line-height: 18px;
            }
            [data-deckzoid-controls] .deckzoid-track-artist {
                color: #adc1c5; font-size: 12px; line-height: 15px;
            }
            [data-deckzoid-controls] button {
                display: grid; place-items: center; width: 42px; height: 38px; padding: 0;
                color: inherit; background: #31525a; border: 0;
                border-radius: 5px; cursor: pointer; touch-action: manipulation;
            }
            [data-deckzoid-controls] button:disabled { opacity: .42; cursor: default; }
            [data-deckzoid-controls] svg { width: 22px; height: 22px; fill: currentColor; }
        `;
        const details = doc.createElement("div");
        details.className = "deckzoid-track-details";
        const title = doc.createElement("div");
        title.className = "deckzoid-track-title";
        const artist = doc.createElement("div");
        artist.className = "deckzoid-track-artist";
        details.append(title, artist);
        group.append(style, details);

        function button(label, command, icon) {
            const button = doc.createElement("button");
            button.type = "button";
            button.tabIndex = -1;
            button.setAttribute("aria-label", label);
            const svg = doc.createElementNS(svgNamespace, "svg");
            svg.setAttribute("viewBox", "0 0 24 24");
            svg.setAttribute("aria-hidden", "true");
            const path = doc.createElementNS(svgNamespace, "path");
            path.setAttribute("d", icon);
            svg.append(path);
            button.append(svg);
            button.addEventListener("click", () => request(command));
            group.append(button);
            return { button, path };
        }

        const toggle = button("Play", "toggle", playIcon);
        const next = button("Next track", "next", nextIcon);

        function fitToHeader() {
            const width = header?.getBoundingClientRect().width;
            if (width > 0) {
                group.style.maxWidth = `${Math.max(0, width - 16)}px`;
            }
        }
        const resize = new doc.defaultView.ResizeObserver(fitToHeader);

        function dispose() {
            resize.disconnect();
            group.remove();
        }

        try {
            menu.insertBefore(group, menu.children[1] ?? null);
            if (header) resize.observe(header);
            fitToHeader();
        } catch (error) {
            dispose();
            throw error;
        }

        function update(playback) {
            const isPlaying = playback.active && !playback.paused;
            title.textContent = playback.title || (playback.active ? "Deckzoid" : "No track playing");
            title.title = playback.title || "";
            artist.textContent = playback.artist || "";
            artist.title = playback.artist || "";
            artist.hidden = !playback.artist;
            toggle.button.setAttribute("aria-label", isPlaying ? "Pause" : "Play");
            toggle.path.setAttribute("d", isPlaying ? pauseIcon : playIcon);
            toggle.button.disabled = !playback.active;
            next.button.disabled = !playback.canSkip;
        }

        update(state);
        return { menu, group, dispose, update };
    }

    function refresh() {
        const menu = document.getElementById("QuickAccess-Menu");
        if (panel && (!panel.group.isConnected || panel.menu !== menu)) {
            panel.dispose();
            panel = undefined;
        }
        if (!panel && menu?.firstElementChild) {
            panel = makeControls(menu);
        }
    }

    function refreshSafely() {
        try {
            refresh();
        } catch (error) {
            console.warn("Deckzoid Quick Access is unavailable", error);
            window[key]?.dispose();
        }
    }

    const timer = window.setInterval(refreshSafely, 200);
    window[key] = {
        update(playback) {
            state = playback;
            panel?.update(state);
        },
        dispose() {
            window.clearInterval(timer);
            panel?.dispose();
            delete window[key];
        },
    };
    refreshSafely();
})();
