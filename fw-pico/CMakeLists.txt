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

set(BUSCRAFT_VERSION "0.4.0" CACHE STRING "Firmware version")
option(BUSCRAFT_SWAP_NRFD_NDAC "NRFD on GP10 and NDAC on GP9, for a board wired with the two crossed" OFF)
option(BUSCRAFT_SWAP_DAV_REN "DAV on GP15 and REN on GP8, for a board wired with the two crossed" OFF)
option(BUSCRAFT_IGNORE_NRFD "Send without watching NRFD, for a board whose NRFD line cannot be read (diagnostics)" OFF)

# craftcore: the line protocol on USB, TCP and Bluetooth, identity, Wi-Fi settings, firmware update and its
# bootloader. Fetched at a pinned commit; -DCRAFTCORE_PATH=/path/to/craftcore uses a local checkout instead.
set(CRAFTCORE_COMMIT "ffdfb47d768fd24186cf7889c85225066231b788" CACHE STRING "craftcore commit to build against")
if(NOT CRAFTCORE_PATH)
    include(FetchContent)
    FetchContent_Declare(craftcore GIT_REPOSITORY https://github.com/hardcraft-ai/craftcore.git GIT_TAG ${CRAFTCORE_COMMIT})
    FetchContent_MakeAvailable(craftcore)
    set(CRAFTCORE_PATH ${craftcore_SOURCE_DIR})
endif()
include(${CRAFTCORE_PATH}/fw-pico/craftcore.cmake)

add_executable(buscraft-pico
    src/main.c
    src/gpib.c
    src/komento.c
)
target_include_directories(buscraft-pico PRIVATE src)
target_compile_definitions(buscraft-pico PRIVATE
    USBD_MANUFACTURER="Hardcraft"
    USBD_PRODUCT="BusCraft GPIB"
    CYW43_HOST_NAME="buscraft"
    BUSCRAFT_SWAP_NRFD_NDAC=$<BOOL:${BUSCRAFT_SWAP_NRFD_NDAC}>
    BUSCRAFT_SWAP_DAV_REN=$<BOOL:${BUSCRAFT_SWAP_DAV_REN}>
    BUSCRAFT_IGNORE_NRFD=$<BOOL:${BUSCRAFT_IGNORE_NRFD}>
)
target_compile_options(buscraft-pico PRIVATE -Wall -Wextra -Wno-unused-parameter)
craft_firmware(buscraft-pico VERSION ${BUSCRAFT_VERSION})
