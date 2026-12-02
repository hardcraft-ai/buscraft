// BusCraft's part of the line protocol: the "++" commands of a GPIB controller, and every other line, which goes
// to the addressed instrument. craftcore calls these.
#pragma once
#include <stdbool.h>
#include <stddef.h>

void komento_init(void);
bool komento_command(const char *line);             // a "++" command without its "++"; false = not one of ours
void komento_line(const char *data, size_t len);    // a line for the instrument
extern const char komento_help[];
