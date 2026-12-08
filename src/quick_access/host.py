import asyncio
import contextlib
import json
import sys
from itertools import count
from urllib.parse import urlsplit


DEBUG_ORIGIN = "http://127.0.0.1:8080"
BINDING = "deckzoidPlaybackRequest"
PANEL = "__deckzoidQuickAccess"


async def attach(session, endpoint, script, state):
    async with session.ws_connect(endpoint, max_msg_size=256 * 1024) as socket:
        identifiers = count(1)

        async def send(method, **params):
            identifier = next(identifiers)
            await socket.send_json({"id": identifier, "method": method, "params": params})
            return identifier

        async def evaluate(expression):
            return await send("Runtime.evaluate", expression=expression)

        await send("Runtime.enable")
        await send("Runtime.addBinding", name=BINDING)
        install_id = await evaluate(script)

        async def relay_state():
            previous = None
            while not socket.closed:
                if state[0] is not None and state[0] != previous:
                    previous = state[0]
                    await evaluate(f"window.{PANEL}?.update({json.dumps(previous)})")
                await asyncio.sleep(0.25)

        relay = asyncio.create_task(relay_state())
        try:
            async for message in socket:
                if message.type != aiohttp.WSMsgType.TEXT:
                    continue
                frame = message.json()
                if frame.get("id") == install_id and (
                    "error" in frame or "exceptionDetails" in frame.get("result", {})
                ):
                    print("deckzoid: Quick Access controls could not attach", file=sys.stderr)
                    return
                params = frame.get("params", {})
                if frame.get("method") == "Runtime.bindingCalled" and params.get("name") == BINDING:
                    command = params.get("payload")
                    if command in ("toggle", "next"):
                        print(command, flush=True)
        finally:
            relay.cancel()
            with contextlib.suppress(asyncio.CancelledError, aiohttp.ClientError, OSError):
                await relay
            if not socket.closed:
                with contextlib.suppress(aiohttp.ClientError, OSError):
                    await evaluate(f"window.{PANEL}?.dispose()")


def is_loopback_ws(endpoint):
    url = urlsplit(endpoint)
    return url.scheme == "ws" and url.netloc == "127.0.0.1:8080"


async def scan(session, script, state):
    active = {}
    try:
        while True:
            try:
                timeout = aiohttp.ClientTimeout(total=2)
                async with session.get(
                    f"{DEBUG_ORIGIN}/json/list", allow_redirects=False, timeout=timeout
                ) as response:
                    response.raise_for_status()
                    targets = await response.json()
            except (aiohttp.ClientError, ValueError, TimeoutError):
                targets = []

            endpoints = {
                target["webSocketDebuggerUrl"]
                for target in targets
                if target.get("type") == "page"
                and (target.get("title") == "SharedJSContext"
                     or target.get("title", "").startswith("QuickAccess"))
                and is_loopback_ws(target.get("webSocketDebuggerUrl", ""))
            }
            for endpoint, task in list(active.items()):
                if task.done() or endpoint not in endpoints:
                    task.cancel()
                    await asyncio.gather(task, return_exceptions=True)
                    del active[endpoint]
            for endpoint in endpoints - active.keys():
                active[endpoint] = asyncio.create_task(attach(session, endpoint, script, state))
            await asyncio.sleep(0.5)
    finally:
        for task in active.values():
            task.cancel()
        await asyncio.gather(*active.values(), return_exceptions=True)


async def main():
    reader = asyncio.StreamReader()
    await asyncio.get_running_loop().connect_read_pipe(
        lambda: asyncio.StreamReaderProtocol(reader), sys.stdin
    )
    state = [None]
    timeout = aiohttp.ClientTimeout(total=None, connect=2, sock_connect=2)
    async with aiohttp.ClientSession(timeout=timeout) as session:
        targets = asyncio.create_task(scan(session, sys.argv[1], state))
        try:
            while True:
                print("state", flush=True)
                response = await reader.readline()
                if not response:
                    break
                active, paused, can_skip, title_size, artist_size = map(int, response.split())
                title = (await reader.readexactly(title_size)).decode("utf-8")
                artist = (await reader.readexactly(artist_size)).decode("utf-8")
                state[0] = {
                    "active": bool(active),
                    "paused": bool(paused),
                    "canSkip": bool(can_skip),
                    "title": title,
                    "artist": artist,
                }
                await asyncio.sleep(0.5)
        except asyncio.IncompleteReadError:
            pass
        finally:
            targets.cancel()
            await asyncio.gather(targets, return_exceptions=True)


if __name__ == "__main__":
    try:
        import aiohttp
    except ImportError:
        print("deckzoid: Quick Access controls require Python aiohttp", file=sys.stderr)
    else:
        asyncio.run(main())
