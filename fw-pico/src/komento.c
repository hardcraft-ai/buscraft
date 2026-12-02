// BusCraft's own "++" commands (GPIB controller) and the lines that go to the instrument. The commands every
// Hardcraft adapter has (++id, ++ver, ++fw, ++wifi, ...) are craftcore's. Replies are text lines ending in "\n".
#include "komento.h"

#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "craft.h"
#include "gpib.h"
#include "pico/stdlib.h"

#define OWN_ADDR 0

static struct {
    uint8_t addr;       // instrument primary address
    bool autoread;      // read the reply after every write
    bool eoi;           // assert EOI with the last byte written
    uint8_t eos;        // 0 CR+LF, 1 CR, 2 LF, 3 nothing appended to writes
    bool eot;           // append eot_char to output when EOI was seen
    char eot_char;
} st = { .addr = 1, .autoread = false, .eoi = true, .eos = 0, .eot = false, .eot_char = '\n' };

static void out(const void *p, size_t n) { craft_out(p, n); }
static void reply(const char *s) { craft_reply(s); }
#define reply_int craft_reply_int
#define is_cmd craft_is_cmd

static void error(gpib_err_t e) {
    reply(e == GPIB_ERR_NO_LISTENER ? "error: no listener\n" : "error: timeout\n");
}

// Reads until EOI (or until the terminator character, when term >= 0) and passes the bytes to the host.
static void do_read(int term) {
    static uint8_t buf[256];
    gpib_read_t r;
    gpib_err_t err;
    bool first = true;
    do {
        // Long replies come in buffer-sized pieces; the instrument stays addressed as talker between them.
        err = gpib_read(st.addr, buf, sizeof buf, term, &r);
        if (r.len) out(buf, r.len);
        if (err != GPIB_OK) {
            if (first || r.len == 0) error(err);
            break;
        }
        first = false;
    } while (!r.eoi && !r.term && r.len == sizeof buf);
    if (r.eoi && st.eot) out(&st.eot_char, 1);
}

static void do_write(const char *data, size_t n) {
    static uint8_t buf[512];
    if (n > sizeof buf - 2) n = sizeof buf - 2;
    memcpy(buf, data, n);
    if (st.eos == 0 || st.eos == 1) buf[n++] = '\r';
    if (st.eos == 0 || st.eos == 2) buf[n++] = '\n';
    gpib_err_t err = gpib_write(st.addr, buf, n, st.eoi);
    if (err != GPIB_OK) { error(err); return; }
    if (st.autoread) do_read(-1);
}

static void set_or_show_bool(bool *v, const char *arg) {
    if (arg) *v = atoi(arg) != 0; else reply_int(*v);
}

// Indexed by GPIO number, so the names follow the pin assignment in gpib.h
static const char *const LINE_NAMES[16] = {
    "DIO1", "DIO2", "DIO3", "DIO4", "DIO5", "DIO6", "DIO7", "DIO8",
    [GPIB_DAV] = "DAV", [GPIB_NRFD] = "NRFD", [GPIB_NDAC] = "NDAC", [GPIB_EOI] = "EOI",
    [GPIB_ATN] = "ATN", [GPIB_IFC] = "IFC", [GPIB_SRQ] = "SRQ", [GPIB_REN] = "REN",
};

// One line: every bus signal with its state, asserted lines in upper case (e.g. "dio1 ... NDAC ... REN").
static void print_lines(uint32_t m) {
    char b[128];
    size_t n = 0;
    for (int i = 0; i < 16; i++) {
        for (const char *s = LINE_NAMES[i]; *s; s++)
            b[n++] = (m & (1u << i)) ? *s : (char)(*s >= 'A' && *s <= 'Z' ? *s + 32 : *s);
        b[n++] = i == 15 ? '\n' : ' ';
    }
    b[n] = 0;
    reply(b);
}

static void selftest(void) {
    int bad;
    uint32_t m = gpib_selftest(&bad);
    if (bad < 0) { reply("selftest ok: no shorts between lines, none stuck low\n"); return; }
    char b[64];
    if (m & (1u << bad)) snprintf(b, sizeof b, "selftest: %s stuck low, all asserted lines:\n", LINE_NAMES[bad]);
    else snprintf(b, sizeof b, "selftest: %s drags other lines along:\n", LINE_NAMES[bad]);
    reply(b);
    print_lines(m);
}

const char komento_help[] =
    "++addr [0-30]  ++auto [0|1]  ++eoi [0|1]  ++eos [0-3]  ++eot_enable [0|1]  ++eot_char [n]\n"
    "++read [eoi|n]  ++read_tmo_ms [ms]  ++spoll [addr]  ++srq  ++clr  ++trg  ++loc  ++llo  ++ifc\n"
    "++ren [0|1]  ++mode  ++lines (bus state, asserted in CAPITALS)  ++diag (handshake of one command byte, step by step)  ++selftest (shorts, lines stuck low; run without instrument)  ++probe (each line asserted alone, instrument connected)  ++term (lines that do not reach the instrument)  ++line name 0|1 (one line by hand)\n";

bool komento_command(const char *line) {
    const char *a;
    if (is_cmd(line, "addr", &a)) {
        if (!a) { reply_int(st.addr); return true; }
        int v = atoi(a);
        if (v < 0 || v > 30) reply("error: address 0-30\n"); else st.addr = (uint8_t)v;
    } else if (is_cmd(line, "auto", &a)) {
        set_or_show_bool(&st.autoread, a);
    } else if (is_cmd(line, "eoi", &a)) {
        set_or_show_bool(&st.eoi, a);
    } else if (is_cmd(line, "eos", &a)) {
        if (!a) { reply_int(st.eos); return true; }
        int v = atoi(a);
        if (v < 0 || v > 3) reply("error: eos 0-3\n"); else st.eos = (uint8_t)v;
    } else if (is_cmd(line, "eot_enable", &a)) {
        set_or_show_bool(&st.eot, a);
    } else if (is_cmd(line, "eot_char", &a)) {
        if (a) st.eot_char = (char)atoi(a); else reply_int(st.eot_char);
    } else if (is_cmd(line, "read", &a)) {
        do_read(a && strcmp(a, "eoi") != 0 ? atoi(a) : -1);
    } else if (is_cmd(line, "read_tmo_ms", &a)) {
        if (a) gpib_set_timeout_ms((uint32_t)atoi(a)); else reply_int((int)gpib_timeout_ms());
    } else if (is_cmd(line, "spoll", &a)) {
        uint8_t status;
        gpib_err_t err = gpib_spoll(a ? (uint8_t)atoi(a) : st.addr, &status);
        if (err != GPIB_OK) error(err); else reply_int(status);
    } else if (is_cmd(line, "srq", &a)) {
        reply_int(gpib_srq());
    } else if (is_cmd(line, "clr", &a)) {
        gpib_err_t err = gpib_addressed(st.addr, GPIB_SDC);
        if (err != GPIB_OK) error(err);
    } else if (is_cmd(line, "trg", &a)) {
        gpib_err_t err = gpib_addressed(st.addr, GPIB_GET);
        if (err != GPIB_OK) error(err);
    } else if (is_cmd(line, "loc", &a)) {
        gpib_err_t err = gpib_addressed(st.addr, GPIB_GTL);
        if (err != GPIB_OK) error(err);
    } else if (is_cmd(line, "llo", &a)) {
        const uint8_t c = GPIB_LLO;
        gpib_err_t err = gpib_command(&c, 1);
        if (err != GPIB_OK) error(err);
    } else if (is_cmd(line, "ifc", &a)) {
        gpib_ifc();
    } else if (is_cmd(line, "ren", &a)) {
        if (a) gpib_ren(atoi(a) != 0);
    } else if (is_cmd(line, "mode", &a)) {
        reply("1\n");  // controller only
    } else if (is_cmd(line, "lines", &a)) {
        print_lines(gpib_lines());
    } else if (is_cmd(line, "diag", &a)) {
        // One command byte (UNL) step by step, bus lines after each step
        uint32_t steps[GPIB_DIAG_STEPS];
        static const char *const what[GPIB_DIAG_STEPS] = {
            "idle", "ATN asserted", "acceptors ready (NRFD released)", "DAV asserted", "accepted (NDAC released)",
            "DAV released", "ATN released"};
        int done = gpib_diag(steps);
        for (int i = 0; i < GPIB_DIAG_STEPS; i++) {
            char b[64];
            snprintf(b, sizeof b, "%-34s ", what[i]);
            reply(b);
            if (i < done) print_lines(steps[i]); else reply("(timeout, not reached)\n");
        }
    } else if (is_cmd(line, "line", &a)) {
        // "++line atn 1": one line by name, asserted (1) or released (0); answers with the bus state
        for (int i = 0; a && i < 16; i++) {
            size_t n = strlen(LINE_NAMES[i]);
            if (strncasecmp(a, LINE_NAMES[i], n) == 0 && a[n] == ' ') gpib_line(i, atoi(a + n) != 0);
        }
        print_lines(gpib_lines());
    } else if (is_cmd(line, "term", &a)) {
        // Pull-downs instead of pull-ups: a line that goes low has no instrument termination behind it
        reply("no termination (CAPITALS): ");
        print_lines(gpib_unterminated());
    } else if (is_cmd(line, "probe", &a)) {
        // Each line asserted alone, instrument connected: what the instrument does in return
        uint32_t out[17];
        gpib_probe(out);
        for (int i = 0; i < 17; i++) {
            char b[16];
            snprintf(b, sizeof b, "%-5s ", i ? LINE_NAMES[i - 1] : "none");
            reply(b);
            print_lines(out[i]);
        }
    } else if (is_cmd(line, "selftest", &a)) {
        selftest();
    } else {
        return false;
    }
    return true;
}

void komento_init(void) {
    gpib_init(OWN_ADDR);
}

void komento_line(const char *data, size_t len) {
    do_write(data, len);
}
