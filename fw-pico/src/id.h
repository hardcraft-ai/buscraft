// Identity of this adapter: a name that is unique on the network and the board's serial number.
#ifndef BUSCRAFT_ID_H
#define BUSCRAFT_ID_H

// "buscraft-xxxxxx": six hex digits hashed from the board's unique id. Host name, mDNS name and the end of the BLE name.
const char *id_name(void);
// The board's unique id as 16 hex digits, the same string as the USB serial number.
const char *id_serial(void);

#endif
