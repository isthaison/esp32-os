set(C6_FW_DIR "${CMAKE_CURRENT_LIST_DIR}/../../c6-firmware/esp32c6-sdio")
set(C6_FW_FILES
    bootloader.bin
    partition-table.bin
    ota_data_initial.bin
    network_adapter.bin)

foreach(file ${C6_FW_FILES})
    if(NOT EXISTS "${C6_FW_DIR}/${file}")
        message(FATAL_ERROR
            "Missing ${C6_FW_DIR}/${file}.\n"
            "Fetch the ESP-Hosted images first:\n"
            "  python3 tools/flash-c6.py --download-only")
    endif()
endforeach()

# EMBED_FILES needs the files at configure time; copy them into the build tree
# so the component never depends on paths outside its own directory.
set(EMBED_DIR "${CMAKE_CURRENT_BINARY_DIR}/c6-firmware")
file(MAKE_DIRECTORY "${EMBED_DIR}")
foreach(file ${C6_FW_FILES})
    configure_file("${C6_FW_DIR}/${file}" "${EMBED_DIR}/${file}" COPYONLY)
endforeach()

idf_component_register(
    SRCS "main.c"
    INCLUDE_DIRS "."
    EMBED_FILES
        "${EMBED_DIR}/bootloader.bin"
        "${EMBED_DIR}/partition-table.bin"
        "${EMBED_DIR}/ota_data_initial.bin"
        "${EMBED_DIR}/network_adapter.bin")
