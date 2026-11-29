cmake_minimum_required(VERSION 3.13)

set(PICO_BOARD pico_w CACHE STRING "Board type")
# The SDK's own import script, used in place from the SDK checkout (PICO_SDK_PATH on the command line or in the environment)
if(NOT PICO_SDK_PATH)
    set(PICO_SDK_PATH $ENV{PICO_SDK_PATH})
endif()
if(NOT PICO_SDK_PATH)
    message(FATAL_ERROR "Set PICO_SDK_PATH to a Pico SDK checkout")
endif()
include(${PICO_SDK_PATH}/external/pico_sdk_import.cmake)

project(buscraft_pico C CXX ASM)
set(CMAKE_C_STANDARD 11)
pico_sdk_init()

set(BUSCRAFT_VERSION "0.3.0" CACHE STRING "Firmware version")
set(BUSCRAFT_BOOT_VERSION "1" CACHE STRING "Bootloader version")
option(BUSCRAFT_SWAP_NRFD_NDAC "NRFD on GP10 and NDAC on GP9, for a board wired with the two crossed" OFF)
option(BUSCRAFT_SWAP_DAV_REN "DAV on GP15 and REN on GP8, for a board wired with the two crossed" OFF)
option(BUSCRAFT_IGNORE_NRFD "Send without watching NRFD, for a board whose NRFD line cannot be read (diagnostics)" OFF)
option(BUSCRAFT_WIFI_POWERSAVE "Wi-Fi power saving (battery builds); off = lowest latency" OFF)
option(BUSCRAFT_BOOT_TEST "Fault injection in the bootloader and the ++fw commands that drive it (update tests only)" OFF)

add_executable(buscraft-pico
    src/main.c
    src/gpib.c
    src/komento.c
    src/net.c
    src/ble.c
    src/id.c
    src/fw.c
)
target_include_directories(buscraft-pico PRIVATE src boot)
target_compile_definitions(buscraft-pico PRIVATE
    BUSCRAFT_VERSION="${BUSCRAFT_VERSION}"
    BUSCRAFT_TARGET="${PICO_BOARD}"
    BUSCRAFT_BOOT_TEST=$<BOOL:${BUSCRAFT_BOOT_TEST}>
    BUSCRAFT_BOOTLOADER=$<BOOL:${PICO_RP2040}>
    USBD_MANUFACTURER="Hardcraft"
    USBD_PRODUCT="BusCraft GPIB"
    PICO_STDIO_DEFAULT_CRLF=0
    CYW43_HOST_NAME="buscraft"
    BUSCRAFT_WIFI_POWERSAVE=$<BOOL:${BUSCRAFT_WIFI_POWERSAVE}>
    BUSCRAFT_SWAP_NRFD_NDAC=$<BOOL:${BUSCRAFT_SWAP_NRFD_NDAC}>
    BUSCRAFT_SWAP_DAV_REN=$<BOOL:${BUSCRAFT_SWAP_DAV_REN}>
    BUSCRAFT_IGNORE_NRFD=$<BOOL:${BUSCRAFT_IGNORE_NRFD}>
)
target_compile_options(buscraft-pico PRIVATE -Wall -Wextra -Wno-unused-parameter)
target_link_libraries(buscraft-pico pico_stdlib pico_flash pico_cyw43_arch_lwip_poll pico_lwip_mdns
    pico_btstack_ble pico_btstack_cyw43 pico_mbedtls pico_rand pico_unique_id)
pico_btstack_make_gatt_header(buscraft-pico PRIVATE "${CMAKE_CURRENT_LIST_DIR}/src/buscraft.gatt")
pico_enable_stdio_usb(buscraft-pico 1)
pico_enable_stdio_uart(buscraft-pico 0)
pico_add_extra_outputs(buscraft-pico)

if(PICO_RP2040)
target_sources(buscraft-pico PRIVATE boot/sha256.c)
# RP2040 boards: the application runs behind the update bootloader (boot/). It is linked to start at slot A instead of the start of
# flash, and without the second stage boot code, which the bootloader image carries. The linker script is the SDK's
# own with those two changes, made at configure time.
file(READ ${PICO_SDK_PATH}/src/rp2_common/pico_crt0/rp2040/memmap_default.ld APP_LD)
string(REPLACE "INCLUDE \"pico_flash_region.ld\"" "FLASH(rx) : ORIGIN = 0x10008000, LENGTH = 0xEE000" APP_LD "${APP_LD}")
string(REGEX REPLACE "\\.boot2 : {[^}]*} > FLASH" "/DISCARD/ : { *(.boot2) }" APP_LD "${APP_LD}")
string(REGEX REPLACE "ASSERT\\(__boot2_end__[^\"]*\"[^\"]*\"\\)" "" APP_LD "${APP_LD}")
file(WRITE ${CMAKE_BINARY_DIR}/memmap_app.ld "${APP_LD}")
pico_set_linker_script(buscraft-pico ${CMAKE_BINARY_DIR}/memmap_app.ld)

add_executable(buscraft-boot boot/main.c boot/sha256.c)
target_include_directories(buscraft-boot PRIVATE boot)
target_compile_definitions(buscraft-boot PRIVATE BOOT_TEST=$<BOOL:${BUSCRAFT_BOOT_TEST}>)
target_compile_options(buscraft-boot PRIVATE -Wall -Wextra -Os)
target_link_libraries(buscraft-boot pico_runtime hardware_flash hardware_watchdog pico_bootrom)
pico_add_extra_outputs(buscraft-boot)

# buscraft-pico-full.uf2: bootloader, application and manifest, for the first installation over USB (BOOTSEL).
# buscraft-pico.fw: the application with its checksum, version and target, for updates through the bootloader.
find_package(Python3 REQUIRED COMPONENTS Interpreter)
add_custom_target(images ALL
    COMMAND ${Python3_EXECUTABLE} ${CMAKE_CURRENT_LIST_DIR}/tools/fwimage.py
            --boot buscraft-boot.bin --app buscraft-pico.bin --version ${BUSCRAFT_VERSION} --boot-version ${BUSCRAFT_BOOT_VERSION}
            --target ${PICO_BOARD} --uf2 buscraft-pico-full.uf2 --fw buscraft-pico.fw
    DEPENDS buscraft-pico buscraft-boot ${CMAKE_CURRENT_LIST_DIR}/tools/fwimage.py
    WORKING_DIRECTORY ${CMAKE_BINARY_DIR})
else()
# RP2350 boards (Pico 2, Pico 2 W) have no update path yet: their ROM has A/B partitions with a trial start, and the
# receiving side of ++fw will write to those. Until then the plain image (buscraft-pico.uf2) is installed over USB (BOOTSEL).
endif()
