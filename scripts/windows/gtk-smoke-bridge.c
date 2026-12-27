// Run from the fresh extraction directory, with no build tools on PATH.
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

int wmain(int argc, wchar_t **argv) {
    if (argc != 2) return 2;
    HMODULE bridge = LoadLibraryExW(argv[1], NULL,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!bridge) {
        fprintf(stderr, "Could not load the isolated adapter (Windows error %lu)\n", GetLastError());
        return 1;
    }
    const char *symbols[] = {
        "luma_request_v1", "luma_free_v1", "luma_rgba_v1", "luma_godot_init"
    };
    for (size_t i = 0; i < sizeof symbols / sizeof *symbols; ++i) {
        if (!GetProcAddress(bridge, symbols[i])) {
            fprintf(stderr, "Missing adapter export %s\n", symbols[i]);
            FreeLibrary(bridge);
            return 1;
        }
    }
    // Exercise the UTF-8 ABI against the bundle just exported by the CLI.
    typedef char *(*Request)(const uint8_t *, size_t);
    typedef void (*Release)(char *);
    Request request = (Request)GetProcAddress(bridge, "luma_request_v1");
    Release release = (Release)GetProcAddress(bridge, "luma_free_v1");
    static const uint8_t input[] = "{\"op\":\"open\",\"path\":\"runtime\"}";
    char *response = request(input, sizeof input - 1);
    int ok = response && strstr(response, "\"bundle\"") && !strstr(response, "\"error\"");
    if (!ok) fprintf(stderr, "Opening the exported bundle failed: %s\n", response ? response : "null");
    release(response);
    // The probe exits immediately, dropping the isolated process and actor.
    if (ok) puts("Isolated Windows adapter loaded and opened the demo runtime.");
    return ok ? 0 : 1;
}
