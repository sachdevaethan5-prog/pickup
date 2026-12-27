"""A small CRM for Pickup in one file. Python 3.9 or later, nothing to install. What it answers is explained in docs/CRM.md.

    python local_crm.py            then paste http://127.0.0.1:8765 in Pickup under Settings > Calls > Your CRM
                                   and open the same address in your browser to call people from there
    python local_crm.py --test     checks itself with made-up calls

People come from people.csv beside this file, one per line: number,name,company
Calls go into the folder "calls": <id>.json, and <id>.flac when the call was recorded.
"""
import csv
import json
import re
import sys
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

PORT = 8765
HERE = Path(__file__).resolve().parent
ID = r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}"
CALL = re.compile(rf"/api/calls/({ID})(/live|/sound)?")
WANTED = re.compile(rf"/api/calls/wanted/({ID})")
# A call you asked for on the page can be made this long.
GOOD_FOR = 20

PAGE = """<!doctype html><html lang="en"><meta charset="utf-8"><title>Example CRM</title>
<style>body{font:16px system-ui;max-width:36rem;margin:2rem auto;padding:0 1rem}li{margin:.5rem 0}button{font:inherit;padding:.3rem .8rem}</style>
<h1>Example CRM</h1><ul id="people"></ul>
<section id="call" hidden><h2 id="who"></h2><p id="ask" hidden>Record this call?
<button data-want="record">Record</button> <button data-want="dont_record">Not now</button></p>
<button data-want="hang_up">End call</button></section>
<dialog id="where"><form method="dialog"><p id="question"></p>
<button value="laptop">Laptop</button> <button value="phone">iPhone</button> <button value="">Cancel</button></form></dialog>
<script>
const $ = (id) => document.getElementById(id);
const post = (path, body) => fetch(path, { method: "POST", headers: { "X-Page": "1" }, body: JSON.stringify(body) }).then((r) => r.json());
let person, now;
fetch("/page/people", { headers: { "X-Page": "1" } }).then((r) => r.json()).then(({ people }) => {
  for (const p of people) {
    const li = document.createElement("li"), call = document.createElement("button");
    li.append(`${p.name}${p.company ? ", " + p.company : ""} `, call);
    call.textContent = "Call";
    call.onclick = () => { person = p; $("question").textContent = `Call ${p.name} on this laptop or on your iPhone?`; $("where").returnValue = ""; $("where").showModal(); };
    $("people").append(li);
  }
});
$("where").onclose = async () => {
  const where = $("where").returnValue;
  if (where) location.href = "pickup:call?request=" + (await post("/page/call", { number: person.number, where })).id;
};
for (const b of document.querySelectorAll("[data-want]")) b.onclick = () => now && post("/page/want", { id: now.id, want: b.dataset.want });
setInterval(async () => {
  now = (await fetch("/page/now", { headers: { "X-Page": "1" } }).then((r) => r.json())).call;
  $("call").hidden = !now;
  if (now) $("who").textContent = `${now.name ?? now.number ?? "Hidden number"}, ${now.recording ? "recording" : now.state}`;
  $("ask").hidden = !now?.asks_to_record;
}, 1000);
</script></html>"""


def digits(number):
    """The last 10 digits, so +1 (555) 555-0142 and 5555550142 are the same person."""
    return re.sub(r"\D", "", number or "")[-10:]


class CRM(BaseHTTPRequestHandler):
    folder = HERE
    wanted = {}  # id: (when it was asked for, the call)
    now = None  # (when Pickup last said so, the call)
    wants = {}  # id of a call: what a button on the page asks for

    def people(self):
        file = self.folder / "people.csv"
        if not file.exists():
            return []
        with file.open(encoding="utf-8-sig", newline="") as rows:
            rows = [row for row in csv.reader(rows) if len(row) >= 2 and digits(row[0])]
        return [{"number": row[0].strip(), "name": row[1].strip(), "company": row[2].strip() if len(row) > 2 else ""} for row in rows]

    def person(self, number):
        for p in self.people():
            if digits(number) == digits(p["number"]):
                return {"kind": "contact", "name": p["name"], "company": p["company"]}
        return None

    def answer(self, status, body=None, kind="application/json"):
        data = body.encode() if isinstance(body, str) else json.dumps(body or {}).encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_request(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        # Under any other name it's a web page that made its own address lead here.
        if urlsplit("//" + self.headers.get("Host", "")).hostname not in ("127.0.0.1", "localhost"):
            return self.answer(403)
        url = urlsplit(self.path)
        if (self.command, url.path) == ("GET", "/"):
            return self.answer(200, PAGE, "text/html; charset=utf-8")
        # Only Pickup sends the one header, and only the page above the other. A web page that tries to reach
        # this PC can't send either.
        if url.path.startswith("/page/"):
            return self.page(url.path, body) if self.headers.get("X-Page") == "1" else self.answer(403)
        if self.headers.get("X-Pickup") != "1":
            return self.answer(403)
        if (self.command, url.path) == ("GET", "/api/ping"):
            return self.answer(200, {"name": "Example CRM"})
        if (self.command, url.path) == ("GET", "/api/lookup"):
            return self.answer(200, {"match": self.person(parse_qs(url.query).get("number", [""])[0])})
        if (self.command, url.path) == ("POST", "/api/open"):
            print("Open:", self.person(json.loads(body).get("number")) or "nobody with that number")
            return self.answer(200)
        wanted = WANTED.fullmatch(url.path)
        if self.command == "GET" and wanted:
            # Once, so one press on Call is one call.
            asked, call = CRM.wanted.pop(wanted[1], (0, None))
            return self.answer(200, call) if call and time.time() - asked < GOOD_FOR else self.answer(404)
        call = CALL.fullmatch(url.path)
        if self.command != "PUT" or not call:
            return self.answer(404)
        id, what = call.groups()
        calls = self.folder / "calls"
        calls.mkdir(exist_ok=True)
        sound = calls / f"{id}.flac"
        if what == "/live":
            now = json.loads(body)
            print(now["state"], now["name"] or now["number"] or "hidden number", "(recording)" if now["recording"] else "")
            CRM.now = (time.time(), None if now["state"] == "ended" else {**now, "id": id})
            want = CRM.wants.pop(id, None)
            return self.answer(200, {"want": want} if want else {})
        if what == "/sound":
            sound.write_bytes(body)
        else:
            if json.loads(body)["recorded"] and not sound.exists():
                return self.answer(409)  # Pickup sends the sound again
            (calls / f"{id}.json").write_bytes(body)
        self.answer(200)

    def page(self, path, body):
        """What the page in your browser asks for."""
        if path == "/page/people":
            return self.answer(200, {"people": self.people()})
        if path == "/page/now":
            said, call = CRM.now or (0, None)
            return self.answer(200, {"call": call if time.time() - said < 10 else None})
        ask = json.loads(body)
        if path == "/page/call" and self.person(ask["number"]) and ask["where"] in ("laptop", "phone"):
            person, id = self.person(ask["number"]), str(uuid.uuid4())
            call = {"number": ask["number"], "name": person["name"], "place": person["company"], "where": ask["where"]}
            CRM.wanted[id] = (time.time(), call)
            return self.answer(200, {"id": id})
        if path == "/page/want" and ask["want"] in ("record", "dont_record", "hang_up"):
            CRM.wants[ask["id"]] = ask["want"]
            return self.answer(200)
        self.answer(400)

    do_GET = do_PUT = do_POST = handle_request

    def log_message(self, *_):
        pass


def test():
    import tempfile
    import threading
    from http.client import HTTPConnection

    with tempfile.TemporaryDirectory() as folder:
        CRM.folder = Path(folder)
        (CRM.folder / "people.csv").write_text("(555) 555-0142,Dana Reyes,Riverside Bar\n", encoding="utf-8")
        server = ThreadingHTTPServer(("127.0.0.1", 0), CRM)
        threading.Thread(target=server.serve_forever, daemon=True).start()

        def ask(method, path, body=None, headers={"X-Pickup": "1"}):
            web = HTTPConnection("127.0.0.1", server.server_port, timeout=5)
            web.request(method, path, body if isinstance(body, bytes) else json.dumps(body or {}), headers)
            answer = web.getresponse()
            return answer.status, json.loads(answer.read())

        id = "/api/calls/7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a10"
        call = {"recorded": True, "note": "Wants a table for six"}
        page = {"X-Page": "1"}
        assert ask("GET", "/api/ping", headers={})[0] == 403
        assert ask("GET", "/api/ping", headers={"X-Pickup": "1", "Host": "example.com"})[0] == 403
        assert ask("GET", "/api/ping") == (200, {"name": "Example CRM"})
        assert ask("GET", "/api/lookup?number=%2B15555550142")[1]["match"]["company"] == "Riverside Bar"
        assert ask("GET", "/api/lookup?number=%2B15555550143")[1] == {"match": None}
        assert ask("PUT", "/api/calls/..%2F..%2Fpeople", call)[0] == 404
        assert ask("PUT", id, call)[0] == 409
        assert ask("PUT", id + "/sound", b"fLaC")[0] == 200
        assert ask("PUT", id, call)[0] == 200
        assert sorted(f.suffix for f in (CRM.folder / "calls").iterdir()) == [".flac", ".json"]
        # Call on the page: only the page can ask, only for someone it has, and the id is good once.
        dana = {"number": "(555) 555-0142", "where": "laptop"}
        assert ask("POST", "/page/call", dana, {})[0] == 403
        assert ask("POST", "/page/call", {**dana, "number": "5555550143"}, page)[0] == 400
        wanted = "/api/calls/wanted/" + ask("POST", "/page/call", dana, page)[1]["id"]
        assert ask("GET", wanted, headers=page)[0] == 403
        assert ask("GET", wanted) == (200, {**dana, "name": "Dana Reyes", "place": "Riverside Bar"})
        assert ask("GET", wanted)[0] == 404
        # A button on the page is the answer to the next update, once.
        live = {"state": "talking", "name": None, "number": None, "recording": False, "asks_to_record": True}
        assert ask("PUT", id + "/live", live) == (200, {})
        now = ask("GET", "/page/now", headers=page)[1]["call"]
        assert now["asks_to_record"] and ask("POST", "/page/want", {"id": now["id"], "want": "record"}, page)[0] == 200
        assert ask("PUT", id + "/live", live)[1] == {"want": "record"}
        assert ask("PUT", id + "/live", {**live, "state": "ended"})[1] == {}
        assert ask("GET", "/page/now", headers=page)[1] == {"call": None}
        server.shutdown()
        server.server_close()
    print("ok")


if __name__ == "__main__":
    if "--test" in sys.argv:
        test()
    else:
        print(f"Paste this in Pickup, and open it in your browser: http://127.0.0.1:{PORT}")
        ThreadingHTTPServer(("127.0.0.1", PORT), CRM).serve_forever()
