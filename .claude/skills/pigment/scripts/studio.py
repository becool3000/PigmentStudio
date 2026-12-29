#!/usr/bin/env python3
"""Keep one headless Pigment Studio session open between shell commands.

  studio.py start [--dir DIR]          Start Studio in the background and wait for it.
  studio.py send  [--dir DIR] FILE|-   Send JSON requests, one per line or as a JSON array.
  studio.py stop  [--dir DIR]          Save a backup recording and close the session.
  studio.py cli   ARGS...              Run any other Studio command, such as: cli guide

DIR (default: .pigment-session) holds the session key, log and backup. Relative
paths in requests resolve against the folder where `start` ran. Studio writes its own
location to studio.json when it installs this skill. Set PIGMENT_STUDIO to use another
executable. A session closes after two idle hours.
"""
import argparse
import json
import os
from multiprocessing.connection import Client, Listener
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import threading
import time

NAMES = ("pigment-studio-ink", "pigment-studio")
WAIT_SECONDS = 90  # per start command, to stay under common shell time limits
START_SECONDS = 300
IDLE_SECONDS = 2 * 60 * 60


def find_studio():
    chosen = os.environ.get("PIGMENT_STUDIO")
    if chosen:
        if Path(chosen).is_file():
            return str(Path(chosen).resolve())
        sys.exit(f"PIGMENT_STUDIO is set to {chosen}, which is not a file.")
    try:
        record = Path(__file__).resolve().parents[1] / "studio.json"
        installed = Path(json.loads(record.read_text(encoding="utf-8"))["studio"])
        if installed.is_file():
            return str(installed)
    except (OSError, ValueError, KeyError):
        pass
    for name in NAMES:
        if found := shutil.which(name):
            return found
    # In a source checkout, use the most recent release build.
    builds = []
    for folder in Path(__file__).resolve().parents:
        if (folder / "Cargo.toml").is_file():
            for name in NAMES:
                builds += folder.glob(f"target/release/{name}.exe")
                builds += folder.glob(f"target/*/release/{name}.exe")
    if builds:
        return str(max(builds, key=lambda path: path.stat().st_mtime))
    sys.exit("Pigment Studio was not found. If it was moved, open it once. Otherwise set "
             "PIGMENT_STUDIO to its executable.")


def serve(folder):
    """Own the Studio process and answer one client at a time."""
    key = secrets.token_bytes(24)
    info = folder / "session.json"
    with open(folder / "studio.log", "w", encoding="utf-8") as log:
        studio = subprocess.Popen([find_studio(), "--serve"], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=log, text=True, encoding="utf-8")

        def ask(line):
            studio.stdin.write(line + "\n")
            studio.stdin.flush()
            reply = studio.stdout.readline()
            if not reply:
                raise RuntimeError("Studio exited.")
            return reply.strip()

        def answer(client):
            """Return False when the client asks to close the session."""
            while (line := client.recv_bytes().decode()) != "bye":
                if line == "stop":
                    # Finish an enabled native autosave before starting the shutdown timeout.
                    info_reply = json.loads(ask(json.dumps({"op": "session_info"})))
                    recovery = info_reply.get("data", {}).get("autosave")
                    if isinstance(recovery, dict) and recovery.get("enabled") and recovery.get("dirty"):
                        native = json.loads(ask(json.dumps({"op": "autosave_now"})))
                        if not native.get("ok"):
                            client.send_bytes(f"Backup failed for the native project. Session remains open. {native.get('error')}".encode())
                            return True
                    saved = json.loads(ask(json.dumps({"op": "save_recording", "path": str(folder / "backup.json")})))
                    if not saved.get("ok"):
                        message = f"Backup failed. Session remains open. {saved.get('error')}"
                        print(message, file=log, flush=True)
                        client.send_bytes(message.encode())
                        return True
                    client.send_bytes(b"Stopped. The strokes are in backup.json.")
                    return False
                client.send_bytes(ask(line).encode())
            return True

        def expire():
            if client := connect(folder):
                with client:
                    client.send_bytes(b"stop")
                    client.recv_bytes()

        try:
            ask('{"op":"ping"}')
            with Listener(("127.0.0.1", 0), authkey=key) as listener:
                info.write_text(json.dumps({"port": listener.address[1], "key": key.hex()}))
                (folder / "starting").unlink(missing_ok=True)
                running = True
                while running and studio.poll() is None:
                    idle = threading.Timer(IDLE_SECONDS, expire)
                    idle.daemon = True
                    idle.start()
                    try:
                        with listener.accept() as client:
                            idle.cancel()
                            running = answer(client)
                    except Exception as error:  # one bad client must not end the session
                        print(f"client: {error!r}", file=log, flush=True)
                    finally:
                        idle.cancel()
        finally:
            info.unlink(missing_ok=True)
            (folder / "starting").unlink(missing_ok=True)
            try:
                studio.stdin.close()
            except BrokenPipeError:
                pass
            try:
                studio.wait(20)
            except subprocess.TimeoutExpired:
                print("Shutdown exceeded 20 seconds. Terminating Studio.", file=log, flush=True)
                studio.kill()
                studio.wait()
            print(f"Studio exit code {studio.returncode}", file=log, flush=True)


def connect(folder):
    try:
        info = json.loads((folder / "session.json").read_text())
        return Client(("127.0.0.1", info["port"]), authkey=bytes.fromhex(info["key"]))
    except (OSError, ValueError):
        return None


def start(folder):
    if client := connect(folder):
        try:
            with client:
                client.send_bytes(b'{"op":"ping"}')
                client.recv_bytes()
                client.send_bytes(b"bye")
            print("Already running.")
            return
        except (EOFError, OSError):  # Studio crashed, and this ping made its session close
            for _ in range(80):
                if not (folder / "session.json").is_file():
                    break
                time.sleep(0.25)
    find_studio()
    folder.mkdir(parents=True, exist_ok=True)
    (folder / ".gitignore").write_text("*\n")
    starting = folder / "starting"
    if not (starting.is_file() and time.time() - starting.stat().st_mtime < START_SECONDS):
        (folder / "session.json").unlink(missing_ok=True)
        starting.touch()
        os.utime(starting)
        flags = {"start_new_session": True}
        if os.name == "nt":
            flags = {"creationflags": subprocess.CREATE_NO_WINDOW | subprocess.CREATE_NEW_PROCESS_GROUP}
        subprocess.Popen([sys.executable, __file__, "_serve", "--dir", str(folder)],
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, **flags)
    for _ in range(WAIT_SECONDS * 4):
        if (folder / "session.json").is_file():
            print("Ready.")
            return
        if not starting.is_file():
            sys.exit(f"Studio did not start. See {folder / 'studio.log'}")
        time.sleep(0.25)
    print("Still starting. Run start again to keep waiting.")


def requests(source):
    text = sys.stdin.read() if source == "-" else Path(source).read_text(encoding="utf-8")
    try:
        whole = json.loads(text)
        return whole if isinstance(whole, list) else [whole]
    except json.JSONDecodeError:
        return [json.loads(line) for line in text.splitlines() if line.strip()]


def send(folder, source):
    batch = requests(source)
    client = connect(folder) or sys.exit("No session is running. Run start first.")
    with client:
        for index, request in enumerate(batch, 1):
            client.send_bytes(json.dumps(request).encode())
            try:
                reply = client.recv_bytes().decode()
            except EOFError:
                sys.exit(f"Studio closed during request {index}. See {folder / 'studio.log'}")
            print(reply, flush=True)
            if not json.loads(reply)["ok"]:
                sys.exit(f"Request {index} of {len(batch)} failed. Later requests were not sent.")
        client.send_bytes(b"bye")


def stop(folder):
    client = connect(folder) or sys.exit("No session is running.")
    with client:
        client.send_bytes(b"stop")
        result = client.recv_bytes().decode()
        if result.startswith("Backup failed"):
            sys.exit(result)
        print(result)


def main():
    if sys.argv[1:2] == ["cli"]:
        # Studio is a windowed program, so Windows gives it output only when asked to.
        done = subprocess.run([find_studio(), *sys.argv[2:]], stdin=subprocess.DEVNULL,
                              stdout=sys.stdout, stderr=sys.stderr)
        sys.exit(done.returncode)
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["start", "send", "stop", "cli", "_serve"], metavar="command")
    parser.add_argument("source", nargs="?", default="-")
    parser.add_argument("--dir", type=Path, default=Path(".pigment-session"))
    args = parser.parse_args()
    folder = args.dir.resolve()
    if args.command == "send":
        send(folder, args.source)
    else:
        {"start": start, "stop": stop, "_serve": serve}[args.command](folder)


if __name__ == "__main__":
    main()
