/*
 * The process of a Winc code plugin.
 *
 * Winc starts this program the first time the plugin is needed and talks to it with JSON-RPC
 * 2.0 over standard input and output. Every message is a Content-Length header, a blank line
 * and a JSON body, the same framing as the Language Server Protocol. Text written to standard
 * error appears in the plugin's output log ("Show Output" in the command palette). JSON is
 * handled by the cJSON library in cjson/.
 */
#include <ctype.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

#include "cjson/cJSON.h"

#define NAME {{name}}
@@if page

/* Open page instances by tab number, with the parameters of winc/pageOpened. */
static cJSON *pages;
static int clicks;
@@end
@@if documents

/* Text documents Winc shares with the plugin, by document id: name and revision. */
static cJSON *documents;
@@end
@@if viewer

/* Requests sent to Winc that wait for an answer: request id to tab number. */
static cJSON *pending;
static int next_id;
@@end

/* Reads one message, or returns NULL when Winc closes standard input. */
static cJSON *read_message(void) {
    char line[1024];
    long length = -1;
    const char *field = "content-length:";
    size_t field_size = strlen(field);
    while (fgets(line, sizeof line, stdin)) {
        if (strcmp(line, "\r\n") == 0 || strcmp(line, "\n") == 0) {
            break;
        }
        int matches = strlen(line) > field_size;
        for (size_t i = 0; matches && i < field_size; i++) {
            matches = tolower((unsigned char)line[i]) == field[i];
        }
        if (matches) {
            length = strtol(line + field_size, NULL, 10);
        }
    }
    if (length < 0) {
        return NULL;
    }
    char *body = malloc((size_t)length + 1);
    if (!body) {
        return NULL;
    }
    size_t got = fread(body, 1, (size_t)length, stdin);
    body[got] = '\0';
    cJSON *message = got == (size_t)length ? cJSON_Parse(body) : NULL;
    free(body);
    return message;
}

/* Writes one message and frees it. */
static void write_message(cJSON *message) {
    cJSON_AddStringToObject(message, "jsonrpc", "2.0");
    char *body = cJSON_PrintUnformatted(message);
    if (body) {
        printf("Content-Length: %zu\r\n\r\n%s", strlen(body), body);
        fflush(stdout);
        cJSON_free(body);
    }
    cJSON_Delete(message);
}

/* A malloc'd string formatted like printf. */
static char *vformatted(const char *pattern, va_list args) {
    va_list again;
    va_copy(again, args);
    int size = vsnprintf(NULL, 0, pattern, again);
    va_end(again);
    char *text = malloc((size_t)size + 1);
    vsnprintf(text, (size_t)size + 1, pattern, args);
    return text;
}

static char *formatted(const char *pattern, ...) {
    va_list args;
    va_start(args, pattern);
    char *text = vformatted(pattern, args);
    va_end(args);
    return text;
}
@@if page|action

/* A message that calls `method`. It takes over `params`. */
static cJSON *call(const char *method, cJSON *params) {
    cJSON *message = cJSON_CreateObject();
    cJSON_AddStringToObject(message, "method", method);
    cJSON_AddItemToObject(message, "params", params);
    return message;
}

static void notify(const char *method, cJSON *params) {
    write_message(call(method, params));
}
@@end
@@if viewer

/* Sends a request to Winc and returns its id. The answer arrives later as a message. */
static int request(const char *method, cJSON *params) {
    cJSON *message = call(method, params);
    cJSON_AddNumberToObject(message, "id", ++next_id);
    write_message(message);
    return next_id;
}
@@end

/* A string field of `object`, or an empty string when it has none. */
static const char *text_of(const cJSON *object, const char *key) {
    const cJSON *item = cJSON_GetObjectItemCaseSensitive(object, key);
    return cJSON_IsString(item) ? item->valuestring : "";
}
@@if page|documents

/* The key that stands for the number `item` in an object. */
static const char *key_of(const cJSON *item, char *key) {
    snprintf(key, 32, "%.0f", cJSON_IsNumber(item) ? item->valuedouble : 0.0);
    return key;
}
@@end
@@if page

/* A page node of the given type with a formatted text. */
static cJSON *node(const char *type, const char *pattern, ...) {
    va_list args;
    va_start(args, pattern);
    char *text = vformatted(pattern, args);
    va_end(args);
    cJSON *node = cJSON_CreateObject();
    cJSON_AddStringToObject(node, "type", type);
    cJSON_AddStringToObject(node, "text", text);
    free(text);
    return node;
}
@@if viewer

/* The length in bytes of the first `count` characters of `text`. */
static int prefix(const char *text, int count) {
    int bytes = 0;
    for (int seen = 0; text[bytes]; bytes++) {
        if (((unsigned char)text[bytes] & 0xC0) != 0x80 && seen++ == count) {
            break;
        }
    }
    return bytes;
}
@@end

/* Sends the whole content of one page. Winc draws the nodes with its own controls. */
static void render(const cJSON *page) {
    cJSON *nodes = cJSON_CreateArray();
    cJSON_AddItemToArray(nodes, node("heading", "%s", NAME));
@@if viewer
    const char *path = text_of(page, "path");
    cJSON *where = node("text", "%s", *path ? path : "A file on a remote host");
    cJSON_AddTrueToObject(where, "muted");
    cJSON_AddItemToArray(nodes, where);
    const cJSON *loaded = cJSON_GetObjectItemCaseSensitive(page, "text");
    const char *content = loaded ? loaded->valuestring : "Reading the file...";
    cJSON_AddItemToArray(nodes, node("code", "%.*s", prefix(content, 2000), content));
@@end
@@if preview
    char key[32];
    const cJSON *source = cJSON_GetObjectItemCaseSensitive(
        documents, key_of(cJSON_GetObjectItemCaseSensitive(cJSON_GetObjectItemCaseSensitive(page, "preview"), "document"), key));
    if (source) {
        cJSON_AddItemToArray(nodes, node("text", "Previewing revision %.0f of %s.", cJSON_GetObjectItemCaseSensitive(source, "revision")->valuedouble, text_of(source, "name")));
    }
@@end
@@if documents
    cJSON_AddItemToArray(nodes, node("text", "Open documents followed: %d.", cJSON_GetArraySize(documents)));
@@end
    cJSON_AddItemToArray(nodes, node("text", "Clicks: %d. Edit main.c to change this page.", clicks));
    cJSON *button = node("button", "Click me");
    cJSON_AddStringToObject(button, "id", "click");
    cJSON_AddTrueToObject(button, "primary");
    cJSON_AddItemToArray(nodes, button);
    cJSON *params = cJSON_CreateObject();
    cJSON_AddStringToObject(params, "page", text_of(page, "page"));
    cJSON_AddItemToObject(params, "tab", cJSON_Duplicate(cJSON_GetObjectItemCaseSensitive(page, "tab"), 1));
    cJSON_AddItemToObject(params, "nodes", nodes);
    notify("winc/render", params);
}

static void render_all(void) {
    const cJSON *page;
    cJSON_ArrayForEach(page, pages) {
        render(page);
    }
}
@@end

/* Handles one message from Winc. Returns 0 when the process should exit. */
static int handle(cJSON *message) {
    const cJSON *method_item = cJSON_GetObjectItemCaseSensitive(message, "method");
    cJSON *params = cJSON_GetObjectItemCaseSensitive(message, "params");
    const cJSON *id = cJSON_GetObjectItemCaseSensitive(message, "id");
    if (!cJSON_IsString(method_item)) {
        /* An answer to a request this process sent. */
@@if viewer
        char key[32];
        cJSON *tab = cJSON_GetObjectItemCaseSensitive(pending, key_of(id, key));
        cJSON *page = tab ? cJSON_GetObjectItemCaseSensitive(pages, key_of(tab, key)) : NULL;
        if (page) {
            const cJSON *error = cJSON_GetObjectItemCaseSensitive(message, "error");
            const cJSON *result = cJSON_GetObjectItemCaseSensitive(message, "result");
            const cJSON *text = cJSON_GetObjectItemCaseSensitive(result, "text");
            const char *shown = error ? text_of(error, "message") : cJSON_IsString(text) ? text->valuestring : "The file is not UTF-8 text.";
            cJSON_DeleteItemFromObjectCaseSensitive(page, "text");
            cJSON_AddStringToObject(page, "text", shown);
            render(page);
        }
        cJSON_DeleteItemFromObjectCaseSensitive(pending, key_of(id, key));
@@end
        return 1;
    }
    const char *method = method_item->valuestring;
    if (strcmp(method, "winc/exit") == 0) {
        return 0;
    } else if (strcmp(method, "winc/initialize") == 0) {
        fprintf(stderr, "%s started, locale %s\n", NAME, text_of(params, "locale"));
@@if page
    } else if (strcmp(method, "winc/pageOpened") == 0) {
        char key[32];
        const cJSON *tab = cJSON_GetObjectItemCaseSensitive(params, "tab");
        cJSON_DeleteItemFromObjectCaseSensitive(pages, key_of(tab, key));
        cJSON_AddItemToObject(pages, key, cJSON_DetachItemViaPointer(message, params));
@@if viewer
        cJSON *read = cJSON_CreateObject();
        const cJSON *remote = cJSON_GetObjectItemCaseSensitive(params, "remote");
        if (*text_of(params, "path")) {
            cJSON_AddStringToObject(read, "path", text_of(params, "path"));
        } else if (remote) {
            cJSON_AddItemToObject(read, "remote", cJSON_Duplicate(remote, 1));
        }
        cJSON_AddItemToObject(read, "tab", cJSON_Duplicate(tab, 1));
        char pending_key[32];
        snprintf(pending_key, sizeof pending_key, "%d", request("winc/readFile", read));
        cJSON_AddNumberToObject(pending, pending_key, tab->valuedouble);
@@end
        render(params);
    } else if (strcmp(method, "winc/pageClosed") == 0) {
        char key[32];
        cJSON_DeleteItemFromObjectCaseSensitive(pages, key_of(cJSON_GetObjectItemCaseSensitive(params, "tab"), key));
    } else if (strcmp(method, "winc/click") == 0 && strcmp(text_of(params, "id"), "click") == 0) {
        clicks++;
        render_all();
@@end
@@if action
    } else if (strcmp(method, "winc/action") == 0) {
        cJSON *notice = cJSON_CreateObject();
        char *text = formatted("Received the action %s.", text_of(params, "action"));
        cJSON_AddStringToObject(notice, "message", text);
        free(text);
        notify("winc/notify", notice);
@@end
@@if documents
    } else if (strcmp(method, "winc/documentOpened") == 0) {
        char key[32];
        cJSON *document = cJSON_CreateObject();
        cJSON_AddStringToObject(document, "name", text_of(params, "name"));
        cJSON_AddNumberToObject(document, "revision", cJSON_GetObjectItemCaseSensitive(params, "revision")->valuedouble);
        key_of(cJSON_GetObjectItemCaseSensitive(params, "document"), key);
        cJSON_DeleteItemFromObjectCaseSensitive(documents, key);
        cJSON_AddItemToObject(documents, key, document);
        fprintf(stderr, "Following %s (%s)\n", text_of(params, "name"), text_of(params, "language"));
@@if page
        render_all();
@@end
    } else if (strcmp(method, "winc/documentChanged") == 0) {
        char key[32];
        cJSON *document = cJSON_GetObjectItemCaseSensitive(documents, key_of(cJSON_GetObjectItemCaseSensitive(params, "document"), key));
        if (document) {
            cJSON_SetNumberValue(cJSON_GetObjectItemCaseSensitive(document, "revision"), cJSON_GetObjectItemCaseSensitive(params, "revision")->valuedouble);
@@if page
            render_all();
@@end
        }
    } else if (strcmp(method, "winc/documentClosed") == 0) {
        char key[32];
        cJSON_DeleteItemFromObjectCaseSensitive(documents, key_of(cJSON_GetObjectItemCaseSensitive(params, "document"), key));
@@if page
        render_all();
@@end
@@end
@@if completion
    } else if (strcmp(method, "winc/completion") == 0) {
        cJSON *item = cJSON_CreateObject();
        cJSON_AddStringToObject(item, "label", "hello");
        cJSON_AddStringToObject(item, "detail", NAME);
        cJSON_AddStringToObject(item, "documentation", "A completion from main.c.");
        cJSON *items = cJSON_CreateArray();
        cJSON_AddItemToArray(items, item);
        cJSON *result = cJSON_CreateObject();
        cJSON_AddItemToObject(result, "items", items);
        cJSON *answer = cJSON_CreateObject();
        cJSON_AddItemToObject(answer, "id", cJSON_Duplicate(id, 1));
        cJSON_AddItemToObject(answer, "result", result);
        write_message(answer);
@@end
    } else if (id) {
        cJSON *error = cJSON_CreateObject();
        cJSON_AddNumberToObject(error, "code", -32601);
        char *text = formatted("%s is not handled", method);
        cJSON_AddStringToObject(error, "message", text);
        free(text);
        cJSON *answer = cJSON_CreateObject();
        cJSON_AddItemToObject(answer, "id", cJSON_Duplicate(id, 1));
        cJSON_AddItemToObject(answer, "error", error);
        write_message(answer);
    }
    return 1;
}

int main(void) {
#ifdef _WIN32
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
#endif
@@if page
    pages = cJSON_CreateObject();
@@end
@@if documents
    documents = cJSON_CreateObject();
@@end
@@if viewer
    pending = cJSON_CreateObject();
@@end
    cJSON *message;
    while ((message = read_message())) {
        int again = handle(message);
        cJSON_Delete(message);
        if (!again) {
            break;
        }
    }
    return 0;
}
