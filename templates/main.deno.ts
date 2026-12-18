// The process of a Winc code plugin.
//
// Winc starts this script the first time the plugin is needed and talks to it with JSON-RPC 2.0
// over standard input and output. Every message is a Content-Length header, a blank line and a
// JSON body, the same framing as the Language Server Protocol. Text written to standard error
// appears in the plugin's output log ("Show Output" in the command palette).
//
// Deno runs this file with `deno run`. Reading standard input and writing standard output
// need no permission flags.

// deno-lint-ignore no-explicit-any
type Json = Record<string, any>;

const NAME: string = {{name}};
@@if page
// Open page instances by tab number, with the parameters of winc/pageOpened.
const pages = new Map<number, Json>();
let clicks = 0;
@@end
@@if documents
// Text documents Winc shares with the plugin, by document id.
const documents = new Map<number, { name: string; revision: number }>();
@@end
@@if viewer
// Requests sent to Winc that wait for an answer: request id to tab number.
const pending = new Map<number, number>();
let nextId = 0;
@@end

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function write(message: Json): void {
  const body = encoder.encode(JSON.stringify({ jsonrpc: "2.0", ...message }));
  Deno.stdout.writeSync(
    encoder.encode(`Content-Length: ${body.length}\r\n\r\n`),
  );
  Deno.stdout.writeSync(body);
}
@@if page|action

function notify(method: string, params: Json): void {
  write({ method, params });
}
@@end
@@if viewer

// Sends a request to Winc and returns its id. The answer arrives later as a message.
function request(method: string, params: Json): number {
  nextId += 1;
  write({ id: nextId, method, params });
  return nextId;
}
@@end
@@if page

// Sends the whole content of one page. Winc draws the nodes with its own controls.
function render(tab: number): void {
  const page = pages.get(tab)!;
  const nodes: Json[] = [{ type: "heading", text: NAME }];
@@if viewer
  nodes.push({
    type: "text",
    muted: true,
    text: page.path || "A file on a remote host",
  });
  nodes.push({
    type: "code",
    text: (page.text ?? "Reading the file...").slice(0, 2000),
  });
@@end
@@if preview
  const source = documents.get(page.preview.document);
  if (source) {
    nodes.push({
      type: "text",
      text: `Previewing revision ${source.revision} of ${source.name}.`,
    });
  }
@@end
@@if documents
  nodes.push({
    type: "text",
    text: `Open documents followed: ${documents.size}.`,
  });
@@end
  nodes.push({
    type: "text",
    text: `Clicks: ${clicks}. Edit main.ts to change this page.`,
  });
  nodes.push({ type: "button", id: "click", text: "Click me", primary: true });
  notify("winc/render", { page: page.page, tab, nodes });
}

function renderAll(): void {
  for (const tab of pages.keys()) {
    render(tab);
  }
}
@@end

function handle(message: Json): void {
  const method: string | undefined = message.method;
  const params: Json = message.params ?? {};
  if (method === undefined) {
    // An answer to a request this process sent.
@@if viewer
    const tab = pending.get(message.id)!;
    pending.delete(message.id);
    if (pages.has(tab)) {
      const text = message.error ? message.error.message : message.result?.text;
      pages.get(tab)!.text = text ?? "The file is not UTF-8 text.";
      render(tab);
    }
@@end
    return;
  }
  switch (method) {
    case "winc/exit":
      Deno.exit(0);
      break;
    case "winc/initialize":
      console.error(`${NAME} started, locale ${params.locale}`);
      break;
@@if page
    case "winc/pageOpened": {
      pages.set(params.tab, params);
@@if viewer
      const where = params.path
        ? { path: params.path }
        : { remote: params.remote };
      pending.set(
        request("winc/readFile", { ...where, tab: params.tab }),
        params.tab,
      );
@@end
      render(params.tab);
      break;
    }
    case "winc/pageClosed":
      pages.delete(params.tab);
      break;
    case "winc/click":
      if (params.id === "click") {
        clicks += 1;
        renderAll();
      }
      break;
@@end
@@if action
    case "winc/action":
      notify("winc/notify", {
        message: `Received the action ${params.action}.`,
      });
      break;
@@end
@@if documents
    case "winc/documentOpened":
      documents.set(params.document, {
        name: params.name,
        revision: params.revision,
      });
      console.error(`Following ${params.name} (${params.language})`);
@@if page
      renderAll();
@@end
      break;
    case "winc/documentChanged":
      if (documents.has(params.document)) {
        documents.get(params.document)!.revision = params.revision;
@@if page
        renderAll();
@@end
      }
      break;
    case "winc/documentClosed":
      documents.delete(params.document);
@@if page
      renderAll();
@@end
      break;
@@end
@@if completion
    case "winc/completion": {
      const item = {
        label: "hello",
        detail: NAME,
        documentation: "A completion from main.ts.",
      };
      write({ id: message.id, result: { items: [item] } });
      break;
    }
@@end
    default:
      if ("id" in message) {
        write({
          id: message.id,
          error: { code: -32601, message: `${method} is not handled` },
        });
      }
  }
}

// Returns the offset of the blank line that ends the header, or -1 when it has not arrived.
function headerEnd(bytes: Uint8Array): number {
  for (let at = 0; at + 3 < bytes.length; at++) {
    if (
      bytes[at] === 13 && bytes[at + 1] === 10 && bytes[at + 2] === 13 &&
      bytes[at + 3] === 10
    ) {
      return at;
    }
  }
  return -1;
}

// Splits standard input into messages as the bytes arrive.
let buffer = new Uint8Array(0);
for await (const chunk of Deno.stdin.readable) {
  const joined = new Uint8Array(buffer.length + chunk.length);
  joined.set(buffer);
  joined.set(chunk, buffer.length);
  buffer = joined;
  for (;;) {
    const end = headerEnd(buffer);
    if (end < 0) {
      break;
    }
    const match = /content-length:\s*(\d+)/i.exec(
      decoder.decode(buffer.subarray(0, end)),
    );
    const length = match ? Number(match[1]) : 0;
    if (buffer.length < end + 4 + length) {
      break;
    }
    const body = decoder.decode(buffer.subarray(end + 4, end + 4 + length));
    buffer = buffer.slice(end + 4 + length);
    handle(JSON.parse(body));
  }
}
