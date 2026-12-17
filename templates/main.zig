// The process of a Winc code plugin.
//
// Winc starts this program the first time the plugin is needed and talks to it with JSON-RPC
// 2.0 over standard input and output. Every message is a Content-Length header, a blank line
// and a JSON body, the same framing as the Language Server Protocol. Text written to standard
// error appears in the plugin's output log ("Show Output" in the command palette).

const std = @import("std");
const Io = std.Io;
const Value = std.json.Value;

const name = {{name}};
@@if page

/// A node of a page. Winc draws the nodes with its own controls.
const Node = struct {
    type: []const u8,
    text: []const u8,
    id: ?[]const u8 = null,
    muted: ?bool = null,
    primary: ?bool = null,
};

/// An open page instance. `params` holds the parameters of `winc/pageOpened`.
const Page = struct {
    params: std.json.Parsed(Value),
@@if viewer
    /// The text of the file the page shows, once read. It lives as long as `params`.
    text: ?[]const u8 = null,
@@end
};
@@end
@@if documents

/// A text document Winc shares with the plugin.
const Document = struct {
    name: []u8,
    revision: i64,
};
@@end

const Outcome = enum { done, kept, exit };

const Plugin = struct {
    gpa: std.mem.Allocator,
    out: *Io.Writer,
@@if page
    /// Open pages by tab number.
    pages: std.AutoArrayHashMapUnmanaged(i64, Page) = .empty,
    clicks: u64 = 0,
@@end
@@if documents
    documents: std.AutoArrayHashMapUnmanaged(i64, Document) = .empty,
@@end
@@if viewer
    /// Requests sent to Winc that wait for an answer: request id to tab number.
    pending: std.AutoArrayHashMapUnmanaged(i64, i64) = .empty,
    next_id: i64 = 0,
@@end

@@if page|documents
    fn deinit(self: *Plugin) void {
@@if page
        for (self.pages.values()) |page| page.params.deinit();
        self.pages.deinit(self.gpa);
@@end
@@if documents
        for (self.documents.values()) |document| self.gpa.free(document.name);
        self.documents.deinit(self.gpa);
@@end
@@if viewer
        self.pending.deinit(self.gpa);
@@end
    }

@@end
    fn send(self: *Plugin, message: anytype) !void {
        const body = try std.json.Stringify.valueAlloc(self.gpa, message, .{ .emit_null_optional_fields = false });
        defer self.gpa.free(body);
        try self.out.print("Content-Length: {d}\r\n\r\n", .{body.len});
        try self.out.writeAll(body);
        try self.out.flush();
    }
@@if page|action

    fn notify(self: *Plugin, method: []const u8, params: anytype) !void {
        try self.send(.{ .jsonrpc = "2.0", .method = method, .params = params });
    }
@@end
@@if viewer

    /// Sends a request to Winc and returns its id. The answer arrives later as a message.
    fn request(self: *Plugin, method: []const u8, params: anytype) !i64 {
        self.next_id += 1;
        try self.send(.{ .jsonrpc = "2.0", .id = self.next_id, .method = method, .params = params });
        return self.next_id;
    }
@@end
@@if page

    /// Sends the whole content of one page.
    fn render(self: *Plugin, tab: i64) !void {
        const page = self.pages.getPtr(tab) orelse return;
        var scratch: std.heap.ArenaAllocator = .init(self.gpa);
        defer scratch.deinit();
        const arena = scratch.allocator();
        const params = get(page.params.value, "params") orelse .null;
        var nodes: std.ArrayList(Node) = .empty;
        try nodes.append(arena, .{ .type = "heading", .text = name });
@@if viewer
        const path = string(get(params, "path"));
        try nodes.append(arena, .{ .type = "text", .muted = true, .text = path orelse "A file on a remote host" });
        const content = page.text orelse "Reading the file...";
        try nodes.append(arena, .{ .type = "code", .text = content[0..prefix(content, 2000)] });
@@end
@@if preview
        const source = if (integer(get(get(params, "preview") orelse .null, "document"))) |id| self.documents.get(id) else null;
        if (source) |document| {
            const text = try std.fmt.allocPrint(arena, "Previewing revision {d} of {s}.", .{ document.revision, document.name });
            try nodes.append(arena, .{ .type = "text", .text = text });
        }
@@end
@@if documents
        try nodes.append(arena, .{ .type = "text", .text = try std.fmt.allocPrint(arena, "Open documents followed: {d}.", .{self.documents.count()}) });
@@end
        try nodes.append(arena, .{ .type = "text", .text = try std.fmt.allocPrint(arena, "Clicks: {d}. Edit src/main.zig to change this page.", .{self.clicks}) });
        try nodes.append(arena, .{ .type = "button", .id = "click", .text = "Click me", .primary = true });
        try self.notify("winc/render", .{ .page = string(get(params, "page")) orelse "", .tab = tab, .nodes = nodes.items });
    }

    fn renderAll(self: *Plugin) !void {
        for (self.pages.keys()) |tab| try self.render(tab);
    }
@@end

    /// Handles one message from Winc. `parsed` is `message` as parsed, which the plugin keeps
    /// when it returns `.kept`.
    fn handle(self: *Plugin, parsed: std.json.Parsed(Value)) !Outcome {
        const message = parsed.value;
        const params = get(message, "params") orelse .null;
        const method = string(get(message, "method")) orelse {
            // An answer to a request this process sent.
@@if viewer
            const id = integer(get(message, "id")) orelse return .done;
            const tab = (self.pending.fetchSwapRemove(id) orelse return .done).value;
            const page = self.pages.getPtr(tab) orelse return .done;
            const result = get(message, "result") orelse .null;
            const text = if (get(message, "error")) |failure|
                string(get(failure, "message")) orelse ""
            else
                string(get(result, "text")) orelse "The file is not UTF-8 text.";
            page.text = try page.params.arena.allocator().dupe(u8, text);
            try self.render(tab);
@@end
            return .done;
        };
        if (std.mem.eql(u8, method, "winc/exit")) {
            return .exit;
        } else if (std.mem.eql(u8, method, "winc/initialize")) {
            std.debug.print("{s} started, locale {s}\n", .{ name, string(get(params, "locale")) orelse "" });
@@if page
        } else if (std.mem.eql(u8, method, "winc/pageOpened")) {
            const tab = integer(get(params, "tab")) orelse return .done;
            if (self.pages.fetchSwapRemove(tab)) |old| old.value.params.deinit();
            try self.pages.put(self.gpa, tab, .{ .params = parsed });
@@if viewer
            const remote = get(params, "remote") orelse .null;
            const id = if (string(get(params, "path"))) |path|
                try self.request("winc/readFile", .{ .path = path, .tab = tab })
            else
                try self.request("winc/readFile", .{ .remote = remote, .tab = tab });
            try self.pending.put(self.gpa, id, tab);
@@end
            try self.render(tab);
            return .kept;
        } else if (std.mem.eql(u8, method, "winc/pageClosed")) {
            const tab = integer(get(params, "tab")) orelse return .done;
            if (self.pages.fetchSwapRemove(tab)) |old| old.value.params.deinit();
        } else if (std.mem.eql(u8, method, "winc/click") and std.mem.eql(u8, string(get(params, "id")) orelse "", "click")) {
            self.clicks += 1;
            try self.renderAll();
@@end
@@if action
        } else if (std.mem.eql(u8, method, "winc/action")) {
            const text = try std.fmt.allocPrint(self.gpa, "Received the action {s}.", .{string(get(params, "action")) orelse ""});
            defer self.gpa.free(text);
            try self.notify("winc/notify", .{ .message = text });
@@end
@@if documents
        } else if (std.mem.eql(u8, method, "winc/documentOpened")) {
            const id = integer(get(params, "document")) orelse return .done;
            const document_name = string(get(params, "name")) orelse "";
            std.debug.print("Following {s} ({s})\n", .{ document_name, string(get(params, "language")) orelse "" });
            if (self.documents.fetchSwapRemove(id)) |old| self.gpa.free(old.value.name);
            try self.documents.put(self.gpa, id, .{
                .name = try self.gpa.dupe(u8, document_name),
                .revision = integer(get(params, "revision")) orelse 0,
            });
@@if page
            try self.renderAll();
@@end
        } else if (std.mem.eql(u8, method, "winc/documentChanged")) {
            const id = integer(get(params, "document")) orelse return .done;
            if (self.documents.getPtr(id)) |document| {
                document.revision = integer(get(params, "revision")) orelse 0;
@@if page
                try self.renderAll();
@@end
            }
        } else if (std.mem.eql(u8, method, "winc/documentClosed")) {
            const id = integer(get(params, "document")) orelse return .done;
            if (self.documents.fetchSwapRemove(id)) |old| self.gpa.free(old.value.name);
@@if page
            try self.renderAll();
@@end
@@end
@@if completion
        } else if (std.mem.eql(u8, method, "winc/completion")) {
            const item = .{ .label = "hello", .detail = name, .documentation = "A completion from src/main.zig." };
            try self.send(.{ .jsonrpc = "2.0", .id = get(message, "id") orelse .null, .result = .{ .items = .{item} } });
@@end
        } else if (get(message, "id")) |id| {
            const text = try std.fmt.allocPrint(self.gpa, "{s} is not handled", .{method});
            defer self.gpa.free(text);
            try self.send(.{ .jsonrpc = "2.0", .id = id, .@"error" = .{ .code = -32601, .message = text } });
        }
        return .done;
    }
};

fn get(value: Value, key: []const u8) ?Value {
    return switch (value) {
        .object => |object| object.get(key),
        else => null,
    };
}

fn string(value: ?Value) ?[]const u8 {
    return switch (value orelse return null) {
        .string => |text| text,
        else => null,
    };
}
@@if page|documents

fn integer(value: ?Value) ?i64 {
    return switch (value orelse return null) {
        .integer => |number| number,
        else => null,
    };
}
@@end
@@if viewer

/// The length in bytes of the first `count` characters of `text`.
fn prefix(text: []const u8, count: usize) usize {
    var characters = std.unicode.Utf8View.initUnchecked(text).iterator();
    var seen: usize = 0;
    while (seen < count and characters.nextCodepointSlice() != null) seen += 1;
    return characters.i;
}
@@end

/// Reads one message, or returns null when Winc closes standard input.
fn readMessage(gpa: std.mem.Allocator, in: *Io.Reader) !?std.json.Parsed(Value) {
    var length: ?usize = null;
    while (true) {
        const line = (try in.takeDelimiter('\n')) orelse return null;
        const header = std.mem.trim(u8, line, " \t\r");
        if (header.len == 0) break;
        const colon = std.mem.indexOfScalar(u8, header, ':') orelse continue;
        if (std.ascii.eqlIgnoreCase(std.mem.trim(u8, header[0..colon], " \t"), "content-length")) {
            length = std.fmt.parseInt(usize, std.mem.trim(u8, header[colon + 1 ..], " \t"), 10) catch null;
        }
    }
    const body = try gpa.alloc(u8, length orelse return null);
    defer gpa.free(body);
    in.readSliceAll(body) catch return null;
    return std.json.parseFromSlice(Value, gpa, body, .{}) catch null;
}

pub fn main(init: std.process.Init) !void {
    const gpa = init.gpa;
    var in_buffer: [4096]u8 = undefined;
    var stdin: Io.File.Reader = .init(.stdin(), init.io, &in_buffer);
    var out_buffer: [4096]u8 = undefined;
    var stdout: Io.File.Writer = .init(.stdout(), init.io, &out_buffer);
    var plugin: Plugin = .{ .gpa = gpa, .out = &stdout.interface };
@@if page|documents
    defer plugin.deinit();
@@end
    while (try readMessage(gpa, &stdin.interface)) |message| {
        const outcome = try plugin.handle(message);
        if (outcome != .kept) message.deinit();
        if (outcome == .exit) break;
    }
}
