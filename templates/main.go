// The process of a Winc code plugin.
//
// Winc starts this program the first time the plugin is needed and talks to it with JSON-RPC
// 2.0 over standard input and output. Every message is a Content-Length header, a blank line
// and a JSON body, the same framing as the Language Server Protocol. Text written to standard
// error appears in the plugin's output log ("Show Output" in the command palette).
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"strconv"
	"strings"
)

const name = {{name}}

// message is a JSON-RPC message from Winc. A message without a method answers a request this
// process sent.
type message struct {
	ID     json.RawMessage `json:"id"`
	Method string          `json:"method"`
	Params json.RawMessage `json:"params"`
	Result json.RawMessage `json:"result"`
	Error  *struct {
		Message string `json:"message"`
	} `json:"error"`
}

var (
	in  = bufio.NewReader(os.Stdin)
	out = bufio.NewWriter(os.Stdout)
)

// readMessage reads one message, or returns nil when Winc closes standard input.
func readMessage() *message {
	length := -1
	for {
		line, err := in.ReadString('\n')
		if err != nil {
			return nil
		}
		line = strings.TrimSpace(line)
		if line == "" {
			break
		}
		if key, value, found := strings.Cut(line, ":"); found && strings.EqualFold(strings.TrimSpace(key), "content-length") {
			length, _ = strconv.Atoi(strings.TrimSpace(value))
		}
	}
	if length < 0 {
		return nil
	}
	body := make([]byte, length)
	if _, err := io.ReadFull(in, body); err != nil {
		return nil
	}
	var m message
	if json.Unmarshal(body, &m) != nil {
		return nil
	}
	return &m
}

func write(m map[string]any) {
	m["jsonrpc"] = "2.0"
	body, _ := json.Marshal(m)
	fmt.Fprintf(out, "Content-Length: %d\r\n\r\n%s", len(body), body)
	out.Flush()
}
@@if page|action

func notify(method string, params any) {
	write(map[string]any{"method": method, "params": params})
}
@@end
@@if page

// pageState is an open page instance, with the parameters of winc/pageOpened.
type pageState struct {
	Page string `json:"page"`
	Tab  int64  `json:"tab"`
@@if viewer

	Path   *string         `json:"path"`
	Remote json.RawMessage `json:"remote"`

	// text is the content of the file the page shows, once read.
	text string
	read bool
@@end
@@if preview

	Preview struct {
		Document int64 `json:"document"`
	} `json:"preview"`
@@end
}
@@end
@@if documents

// document is a text document Winc shares with the plugin.
type document struct {
	name     string
	revision int64
}
@@end

type plugin struct {
@@if page
	// pages are the open page instances by tab number.
	pages  map[int64]*pageState
	clicks int
@@end
@@if documents
	// documents are the followed documents by document id.
	documents map[int64]*document
@@end
@@if viewer
	// pending maps the id of a request sent to Winc to the tab that waits for the answer.
	pending map[int64]int64
	nextID  int64
@@end
}
@@if viewer

// request sends a request to Winc and returns its id. The answer arrives later as a message.
func (p *plugin) request(method string, params any) int64 {
	p.nextID++
	write(map[string]any{"id": p.nextID, "method": method, "params": params})
	return p.nextID
}
@@end
@@if page

// render sends the whole content of one page. Winc draws the nodes with its own controls.
func (p *plugin) render(page *pageState) {
	nodes := []map[string]any{{"type": "heading", "text": name}}
@@if viewer
	shown := "A file on a remote host"
	if page.Path != nil && *page.Path != "" {
		shown = *page.Path
	}
	text := "Reading the file..."
	if page.read {
		text = page.text
	}
	nodes = append(nodes,
		map[string]any{"type": "text", "muted": true, "text": shown},
		map[string]any{"type": "code", "text": truncate(text, 2000)},
	)
@@end
@@if preview
	if source, ok := p.documents[page.Preview.Document]; ok {
		nodes = append(nodes, map[string]any{"type": "text", "text": fmt.Sprintf("Previewing revision %d of %s.", source.revision, source.name)})
	}
@@end
@@if documents
	nodes = append(nodes, map[string]any{"type": "text", "text": fmt.Sprintf("Open documents followed: %d.", len(p.documents))})
@@end
	nodes = append(nodes,
		map[string]any{"type": "text", "text": fmt.Sprintf("Clicks: %d. Edit main.go to change this page.", p.clicks)},
		map[string]any{"type": "button", "id": "click", "text": "Click me", "primary": true},
	)
	notify("winc/render", map[string]any{"page": page.Page, "tab": page.Tab, "nodes": nodes})
}

func (p *plugin) renderAll() {
	for _, page := range p.pages {
		p.render(page)
	}
}
@@end
@@if viewer

// truncate keeps the first n characters of text.
func truncate(text string, n int) string {
	runes := []rune(text)
	if len(runes) > n {
		return string(runes[:n])
	}
	return text
}
@@end

// handle handles one message from Winc. It returns false when the process should exit.
func (p *plugin) handle(m *message) bool {
	if m.Method == "" {
		// An answer to a request this process sent.
@@if viewer
		var id int64
		_ = json.Unmarshal(m.ID, &id)
		tab, ok := p.pending[id]
		delete(p.pending, id)
		if page := p.pages[tab]; ok && page != nil {
			var result struct {
				Text *string `json:"text"`
			}
			_ = json.Unmarshal(m.Result, &result)
			page.read = true
			switch {
			case m.Error != nil:
				page.text = m.Error.Message
			case result.Text != nil:
				page.text = *result.Text
			default:
				page.text = "The file is not UTF-8 text."
			}
			p.render(page)
		}
@@end
		return true
	}
	switch m.Method {
	case "winc/exit":
		return false
	case "winc/initialize":
		var params struct {
			Locale string `json:"locale"`
		}
		_ = json.Unmarshal(m.Params, &params)
		fmt.Fprintf(os.Stderr, "%s started, locale %s\n", name, params.Locale)
@@if page
	case "winc/pageOpened":
		page := &pageState{}
		if json.Unmarshal(m.Params, page) != nil {
			return true
		}
		p.pages[page.Tab] = page
@@if viewer
		read := map[string]any{"tab": page.Tab}
		if page.Path != nil && *page.Path != "" {
			read["path"] = *page.Path
		} else {
			read["remote"] = page.Remote
		}
		p.pending[p.request("winc/readFile", read)] = page.Tab
@@end
		p.render(page)
	case "winc/pageClosed":
		var params struct {
			Tab int64 `json:"tab"`
		}
		_ = json.Unmarshal(m.Params, &params)
		delete(p.pages, params.Tab)
	case "winc/click":
		var params struct {
			ID string `json:"id"`
		}
		_ = json.Unmarshal(m.Params, &params)
		if params.ID == "click" {
			p.clicks++
			p.renderAll()
		}
@@end
@@if action
	case "winc/action":
		var params struct {
			Action string `json:"action"`
		}
		_ = json.Unmarshal(m.Params, &params)
		notify("winc/notify", map[string]any{"message": fmt.Sprintf("Received the action %s.", params.Action)})
@@end
@@if documents
	case "winc/documentOpened":
		var params struct {
			Document int64  `json:"document"`
			Name     string `json:"name"`
			Language string `json:"language"`
			Revision int64  `json:"revision"`
		}
		_ = json.Unmarshal(m.Params, &params)
		p.documents[params.Document] = &document{params.Name, params.Revision}
		fmt.Fprintf(os.Stderr, "Following %s (%s)\n", params.Name, params.Language)
@@if page
		p.renderAll()
@@end
	case "winc/documentChanged":
		var params struct {
			Document int64 `json:"document"`
			Revision int64 `json:"revision"`
		}
		_ = json.Unmarshal(m.Params, &params)
		if document, ok := p.documents[params.Document]; ok {
			document.revision = params.Revision
@@if page
			p.renderAll()
@@end
		}
	case "winc/documentClosed":
		var params struct {
			Document int64 `json:"document"`
		}
		_ = json.Unmarshal(m.Params, &params)
		delete(p.documents, params.Document)
@@if page
		p.renderAll()
@@end
@@end
@@if completion
	case "winc/completion":
		item := map[string]any{"label": "hello", "detail": name, "documentation": "A completion from main.go."}
		write(map[string]any{"id": m.ID, "result": map[string]any{"items": []any{item}}})
@@end
	default:
		if len(m.ID) > 0 {
			write(map[string]any{"id": m.ID, "error": map[string]any{"code": -32601, "message": m.Method + " is not handled"}})
		}
	}
	return true
}

func main() {
	p := &plugin{}
@@if page
	p.pages = map[int64]*pageState{}
@@end
@@if documents
	p.documents = map[int64]*document{}
@@end
@@if viewer
	p.pending = map[int64]int64{}
@@end
	for m := readMessage(); m != nil; m = readMessage() {
		if !p.handle(m) {
			return
		}
	}
}
