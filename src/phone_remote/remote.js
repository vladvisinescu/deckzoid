const token = location.hash.slice(1);
const paired = /^[a-f0-9]{32}$/.test(token);
const headers = { Authorization: `Bearer ${token}` };

const element = (id) => document.getElementById(id);
const status = element("status");
const currentTrack = element("current-track");
const emptyTitle = element("empty-title");
const wheel = element("wheel");
const wheelTracks = element("wheel-tracks");
const albumDetails = element("album-details");
const albumTitle = element("album-title");
const artist = element("artist");
const timeline = element("timeline");
const progress = element("progress");
const elapsed = element("elapsed");
const duration = element("duration");
const toggleIcon = element("toggle-icon");
const previous = element("previous");
const toggle = element("toggle");
const next = element("next");
const volume = element("volume");
const volumeValue = element("volume-value");

let timer;
let requestVersion = 0;
let commandPending = false;
let wheelState;
let wheelFrame;
const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)");

function render(playback, message) {
    const track = playback?.track;
    const playing = track && !track.paused;
    const detail = message ?? (track ? (playing ? "Playing" : "Paused") : "Start music on your Deck.");
    if (status.textContent !== detail) status.textContent = detail;
    const trackLabel = track?.title || "";
    if (currentTrack.textContent !== trackLabel) currentTrack.textContent = trackLabel;
    emptyTitle.hidden = Boolean(playback?.album);
    emptyTitle.textContent = trackLabel || "No track playing";
    renderWheel(playback?.album);
    albumDetails.hidden = !track;
    albumTitle.hidden = !playback?.album;
    albumTitle.textContent = playback?.album?.title || "";
    artist.textContent = track?.artist || "";
    timeline.hidden = !track;
    if (track) {
        progress.hidden = !track.duration;
        progress.max = track.duration || 1;
        progress.value = track.position;
        elapsed.textContent = formatTime(track.position);
        duration.textContent = track.duration ? formatTime(track.duration) : "";
    }
    previous.disabled = !track?.can_previous;
    next.disabled = !track?.can_next;
    toggle.disabled = !track;
    toggle.setAttribute("aria-label", playing ? "Pause" : "Play");
    toggleIcon.setAttribute("d", playing ? "M7 5h4v14H7zm6 0h4v14h-4z" : "m8 5 12 7-12 7z");
    volume.disabled = !playback;
    if (!volume.matches(":active")) {
        if (playback) volume.value = playback.volume;
        volumeValue.textContent = playback ? `${volume.value}%` : "—";
    }
}

function renderWheel(album) {
    wheel.hidden = !album;
    if (!album) {
        cancelAnimationFrame(wheelFrame);
        if (wheelState) wheelTracks.replaceChildren();
        wheelState = undefined;
        return;
    }
    if (wheelState?.album === album.id && wheelState.current === album.current) return;

    cancelAnimationFrame(wheelFrame);
    const target = album.current;
    const previousPosition = wheelState?.album === album.id ? wheelState.position : target;
    // The server supplies six neighbors. Reset for jumps beyond the visible wheel.
    const from = !reduceMotion.matches && Math.abs(previousPosition - target) <= 2
        ? previousPosition : target;
    wheelState = { album: album.id, current: target, position: from };

    const rows = album.titles.map((title, offset) => {
        const index = album.first + offset;
        const row = document.createElement("div");
        row.className = "wheel-row";
        row.classList.toggle("current", index === target);
        const number = document.createElement("span");
        number.className = "wheel-number";
        number.textContent = String(index + 1).padStart(2, "0");
        const label = document.createElement("span");
        label.className = "wheel-title";
        label.textContent = title;
        row.append(number, label);
        return row;
    });
    wheelTracks.replaceChildren(...rows);

    const start = performance.now();
    function draw(now) {
        const fraction = from === target ? 1 : Math.min((now - start) / 420, 1);
        const eased = fraction * fraction * (3 - 2 * fraction);
        const position = from + (target - from) * eased;
        wheelState.position = position;
        rows.forEach((row, index) => {
            const offset = album.first + index - position;
            row.style.transform = `translateY(calc(-50% + ${offset} * var(--row-height)))`;
            row.style.opacity = Math.pow(Math.max(0, 1 - Math.abs(offset) / 3.5), 1.45);
        });
        if (fraction < 1) wheelFrame = requestAnimationFrame(draw);
    }
    draw(start);
}

function formatTime(seconds) {
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

async function request(path, method) {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 3000);
    try {
        const response = await fetch(path, { method, headers, signal: controller.signal });
        if (response.status === 401) throw new Error("Scan the current QR code on your Deck.");
        if (!response.ok) throw new Error("Deckzoid could not complete the request.");
        if (method === "GET") return await response.json();
    } catch (error) {
        if (error.name === "AbortError" || error instanceof TypeError) {
            throw new Error("Remote disconnected. Check Wi-Fi or scan the QR code again.");
        }
        throw error;
    } finally {
        clearTimeout(timeout);
    }
}

async function refresh() {
    clearTimeout(timer);
    if (document.hidden || commandPending) return;
    const version = ++requestVersion;
    try {
        const playback = await request("/api/state", "GET");
        if (version === requestVersion) render(playback);
    } catch (error) {
        if (version === requestVersion) render(null, error.message);
    } finally {
        if (version === requestVersion) timer = setTimeout(refresh, 800);
    }
}

async function send(path) {
    if (commandPending) return;
    commandPending = true;
    ++requestVersion;
    clearTimeout(timer);
    try {
        await request(path, "POST");
    } catch (error) {
        render(null, error.message);
    } finally {
        commandPending = false;
        // The player publishes its updated state after processing the command.
        timer = setTimeout(refresh, 150);
    }
}

if (paired) {
    for (const button of [previous, toggle, next]) {
        button.addEventListener("click", () => send(`/api/transport/${button.id}`));
    }
    volume.addEventListener("input", () => { volumeValue.textContent = `${volume.value}%`; });
    volume.addEventListener("change", () => send(`/api/volume/${volume.value}`));
    document.addEventListener("visibilitychange", refresh);
    refresh();
} else {
    render(null, "Scan the QR code on your Deck to connect.");
}
