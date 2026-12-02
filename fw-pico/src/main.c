// BusCraft on a Raspberry Pi Pico: a GPIB controller behind the Hardcraft line protocol (USB serial, and on a board
// with a radio a TCP socket on port 5025 and Bluetooth LE). craftcore brings the links, identity, Wi-Fi settings and
// firmware update; this firmware adds the bus.
#include "craft.h"
#include "komento.h"

int main(void) {
    static const craft_device_t device = {
        .name = "buscraft", .title = "BusCraft", .what = "BusCraft GPIB adapter", .service = "_scpi-raw",
        .command = komento_command, .line = komento_line, .help = komento_help,
    };
    komento_init();
    craft_init(&device);
    for (;;) craft_poll();
}
