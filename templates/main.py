"""The process of a Winc code plugin.

Winc starts this script the first time the plugin is needed and talks to it with JSON-RPC 2.0
over standard input and output. Every message is a Content-Length header, a blank line and a
JSON body, the same framing as the Language Server Protocol. Text printed to standard error
appears in the plugin's output log ("Show Output" in the command palette).
"""

import json
import sys

NAME = {{name}}
@@if page
# Open page instances by tab number, with the parameters of winc/pageOpened.
pages = {}
clicks = 0
@@end
@@if documents
# Text documents Winc shares with the plugin, by document id.
documents = {}
@@end
@@if viewer
# Requests sent to Winc that wait for an answer: request id to tab number.
pending = {}
next_id = 0
@@end


def read_message():
    """Reads one message, or returns None when Winc closes standard input."""
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        name, _, value = line.partition(b":")
        if name.strip().lower() == b"content-length":
            length = int(value)
    if length is None:
        return None
    return json.loads(sys.stdin.buffer.read(length))


def write(message):
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def notify(method, params):
    write({"method": method, "params": params})
@@if viewer


def request(method, params):
    """Sends a request to Winc and returns its id. The answer arrives later as a message."""
    global next_id
    next_id += 1
    write({"id": next_id, "method": method, "params": params})
    return next_id
@@end
@@if page


def render(tab):
    """Sends the whole content of one page. Winc draws the nodes with its own controls."""
    page = pages[tab]
    nodes = [{"type": "heading", "text": NAME}]
@@if viewer
    nodes.append(
        {
            "type": "text",
            "muted": True,
            "text": page.get("path") or "A file on a remote host",
        }
    )
    nodes.append(
        {"type": "code", "text": page.get("text", "Reading the file...")[:2000]}
    )
@@end
@@if preview
    source = documents.get(page["preview"]["document"])
    if source:
        nodes.append(
            {
                "type": "text",
                "text": f"Previewing revision {source['revision']} of {source['name']}.",
            }
        )
@@end
@@if documents
    nodes.append(
        {"type": "text", "text": f"Open documents followed: {len(documents)}."}
    )
@@end
    nodes.append(
        {"type": "text", "text": f"Clicks: {clicks}. Edit main.py to change this page."}
    )
    nodes.append({"type": "button", "id": "click", "text": "Click me", "primary": True})
    notify("winc/render", {"page": page["page"], "tab": tab, "nodes": nodes})


def render_all():
    for tab in pages:
        render(tab)
@@end


def handle(message):
@@if page
    global clicks
@@end
    method = message.get("method")
    params = message.get("params") or {}
    if method is None:
        # An answer to a request this process sent.
@@if viewer
        tab = pending.pop(message.get("id"), None)
        if tab in pages:
            error = message.get("error")
            result = message.get("result") or {}
            pages[tab]["text"] = (
                error["message"]
                if error
                else result.get("text", "The file is not UTF-8 text.")
            )
            render(tab)
@@end
        return
    if method == "winc/exit":
        sys.exit(0)
    elif method == "winc/initialize":
        print(
            f"{NAME} started, locale {params.get('locale')}",
            file=sys.stderr,
            flush=True,
        )
@@if page
    elif method == "winc/pageOpened":
        pages[params["tab"]] = params
@@if viewer
        where = {key: params[key] for key in ("path", "remote") if params.get(key)}
        read = request("winc/readFile", {**where, "tab": params["tab"]})
        pending[read] = params["tab"]
@@end
        render(params["tab"])
    elif method == "winc/pageClosed":
        pages.pop(params.get("tab"), None)
    elif method == "winc/click" and params.get("id") == "click":
        clicks += 1
        render_all()
@@end
@@if action
    elif method == "winc/action":
        notify(
            "winc/notify", {"message": f"Received the action {params.get('action')}."}
        )
@@end
@@if documents
    elif method == "winc/documentOpened":
        documents[params["document"]] = {
            "name": params["name"],
            "revision": params["revision"],
        }
        print(
            f"Following {params['name']} ({params['language']})",
            file=sys.stderr,
            flush=True,
        )
@@if page
        render_all()
@@end
    elif method == "winc/documentChanged":
        if params["document"] in documents:
            documents[params["document"]]["revision"] = params["revision"]
@@if page
            render_all()
@@end
    elif method == "winc/documentClosed":
        documents.pop(params.get("document"), None)
@@if page
        render_all()
@@end
@@end
@@if completion
    elif method == "winc/completion":
        item = {
            "label": "hello",
            "detail": NAME,
            "documentation": "A completion from main.py.",
        }
        write({"id": message["id"], "result": {"items": [item]}})
@@end
    elif "id" in message:
        write(
            {
                "id": message["id"],
                "error": {"code": -32601, "message": f"{method} is not handled"},
            }
        )


def main():
    while True:
        message = read_message()
        if message is None:
            return
        handle(message)


main()
