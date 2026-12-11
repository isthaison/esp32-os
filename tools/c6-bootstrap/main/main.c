//! Temporary ESP-IDF provisioning firmware: flash the onboard ESP32-C6 with
//! ESP-Hosted over the SDIO link that already connects it to the P4.
//!
//! The only extra hardware is one wire from C6 IO9 (J2 pin 6) to a free P4
//! GPIO (default GPIO48, J1 pin 33) so the C6 can be put into download mode.
//!
//! Uses Espressif's esp-serial-flasher component (SDIO port), which implements
//! the whole ROM/stub protocol and MD5 verification.
//!
//! Progress is printed as `C6_PROVISION_OK` / `C6_PROVISION_FAIL` so that
//! tools/flash-c6-sdio.sh can watch the console and restore the Rust firmware.

#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

#include "esp32_sdio_port.h"
#include "esp_loader.h"
#include "esp_loader_error.h"

#define TAG "c6-bootstrap"

#define C6_RESET_GPIO ((gpio_num_t)CONFIG_C6_RESET_GPIO)
#define C6_BOOT_GPIO ((gpio_num_t)CONFIG_C6_BOOT_GPIO)

#define C6_SDIO_CLK_GPIO GPIO_NUM_18
#define C6_SDIO_CMD_GPIO GPIO_NUM_19
#define C6_SDIO_D0_GPIO GPIO_NUM_14
#define C6_SDIO_D1_GPIO GPIO_NUM_15
#define C6_SDIO_D2_GPIO GPIO_NUM_16
#define C6_SDIO_D3_GPIO GPIO_NUM_17

#define FLASH_BLOCK_SIZE 4096

// Images embedded by EMBED_FILES (see main/CMakeLists.txt).
extern const uint8_t bootloader_bin_start[] asm("_binary_bootloader_bin_start");
extern const uint8_t bootloader_bin_end[] asm("_binary_bootloader_bin_end");
extern const uint8_t partition_table_bin_start[] asm("_binary_partition_table_bin_start");
extern const uint8_t partition_table_bin_end[] asm("_binary_partition_table_bin_end");
extern const uint8_t ota_data_initial_bin_start[] asm("_binary_ota_data_initial_bin_start");
extern const uint8_t ota_data_initial_bin_end[] asm("_binary_ota_data_initial_bin_end");
extern const uint8_t network_adapter_bin_start[] asm("_binary_network_adapter_bin_start");
extern const uint8_t network_adapter_bin_end[] asm("_binary_network_adapter_bin_end");

typedef struct {
    const char *name;
    const uint8_t *start;
    const uint8_t *end;
    uint32_t address;
} image_t;

static const image_t IMAGES[] = {
    {"bootloader", bootloader_bin_start, bootloader_bin_end, 0x00000},
    {"partition-table", partition_table_bin_start, partition_table_bin_end, 0x08000},
    {"ota_data_initial", ota_data_initial_bin_start, ota_data_initial_bin_end, 0x0d000},
    {"network_adapter", network_adapter_bin_start, network_adapter_bin_end, 0x10000},
};

static const char *error_name(esp_loader_error_t err)
{
    switch (err) {
    case ESP_LOADER_SUCCESS: return "success";
    case ESP_LOADER_ERROR_FAIL: return "unspecified failure";
    case ESP_LOADER_ERROR_TIMEOUT: return "timeout";
    case ESP_LOADER_ERROR_IMAGE_SIZE: return "image larger than flash";
    case ESP_LOADER_ERROR_INVALID_MD5: return "MD5 mismatch";
    case ESP_LOADER_ERROR_INVALID_PARAM: return "invalid parameter";
    case ESP_LOADER_ERROR_INVALID_TARGET: return "invalid target";
    case ESP_LOADER_ERROR_UNSUPPORTED_CHIP: return "unsupported chip";
    case ESP_LOADER_ERROR_UNSUPPORTED_FUNC: return "unsupported function";
    case ESP_LOADER_ERROR_INVALID_RESPONSE: return "invalid response";
    default: return "unexpected error";
    }
}

static void __attribute__((noreturn)) fail(const char *stage, esp_loader_error_t err)
{
    ESP_LOGE(TAG, "C6_PROVISION_FAIL: %s: %s (%d)", stage, error_name(err), (int)err);
    while (true) {
        vTaskDelay(pdMS_TO_TICKS(2000));
        ESP_LOGE(TAG, "C6_PROVISION_FAIL: %s: %s (%d)", stage, error_name(err), (int)err);
    }
}

static esp_loader_error_t flash_image(esp_loader_t *loader, const image_t *image)
{
    static uint8_t block[FLASH_BLOCK_SIZE];

    const uint32_t size = (uint32_t)(image->end - image->start);
    if (size == 0) {
        return ESP_LOADER_ERROR_INVALID_PARAM;
    }

    esp_loader_flash_cfg_t cfg = {
        .offset = image->address,
        .image_size = size,
        .block_size = sizeof(block),
    };

    ESP_LOGI(TAG, "Flashing %s: %" PRIu32 " bytes at 0x%05" PRIx32,
             image->name, size, image->address);

    esp_loader_error_t err = esp_loader_flash_start(loader, &cfg);
    if (err != ESP_LOADER_SUCCESS) {
        return err;
    }

    uint32_t written = 0;
    int reported = 0;
    while (written < size) {
        uint32_t chunk = size - written;
        if (chunk > sizeof(block)) {
            chunk = sizeof(block);
        }
        memcpy(block, image->start + written, chunk);

        err = esp_loader_flash_write(loader, &cfg, block, chunk);
        if (err != ESP_LOADER_SUCCESS) {
            return err;
        }

        written += chunk;
        int percent = (int)(((uint64_t)written * 100) / size);
        if (percent >= reported + 10 || written == size) {
            reported = percent;
            ESP_LOGI(TAG, "  %s: %d%% (%" PRIu32 "/%" PRIu32 ")",
                     image->name, percent, written, size);
        }
    }

    err = esp_loader_flash_finish(loader, &cfg);
    if (err == ESP_LOADER_SUCCESS) {
        ESP_LOGI(TAG, "Verified %s", image->name);
    }
    return err;
}

void app_main(void)
{
    static esp_loader_t loader;

    esp32_sdio_port_t port = {
        .port.ops = &esp32_sdio_ops,
        .slot = SDMMC_HOST_SLOT_1,
        .max_freq_khz = SDMMC_FREQ_DEFAULT,
        .sdio_clk_pin = C6_SDIO_CLK_GPIO,
        .sdio_d0_pin = C6_SDIO_D0_GPIO,
        .sdio_d1_pin = C6_SDIO_D1_GPIO,
        .sdio_d2_pin = C6_SDIO_D2_GPIO,
        .sdio_d3_pin = C6_SDIO_D3_GPIO,
        .sdio_cmd_pin = C6_SDIO_CMD_GPIO,
        .reset_pin = C6_RESET_GPIO,
        .boot_pin = C6_BOOT_GPIO,
        .bus_width = SDIO_4BIT,
    };

    ESP_LOGI(TAG, "ESP32-C6 SDIO bootstrap");
    ESP_LOGI(TAG, "SDIO slot 1: CLK=GPIO18 CMD=GPIO19 D0..D3=GPIO14..17");
    ESP_LOGI(TAG, "RESET=GPIO%d  BOOT=GPIO%d (wire to J2 pin 6 / C6_IO9)",
             (int)C6_RESET_GPIO, (int)C6_BOOT_GPIO);

    esp_loader_error_t err = esp_loader_init_sdio(&loader, &port.port);
    if (err != ESP_LOADER_SUCCESS) {
        fail("SDIO port init", err);
    }

    esp_loader_connect_args_t args = ESP_LOADER_CONNECT_DEFAULT();
    args.trials = 5;
    ESP_LOGI(TAG, "Resetting the C6 into SDIO download mode...");
    err = esp_loader_connect(&loader, &args);
    if (err != ESP_LOADER_SUCCESS) {
        fail("connect to C6", err);
    }

    target_chip_t chip = esp_loader_get_target(&loader);
    if (chip != ESP32C6_CHIP) {
        ESP_LOGE(TAG, "Detected target id %d, expected ESP32-C6 (%d)",
                 (int)chip, (int)ESP32C6_CHIP);
        fail("target detection", ESP_LOADER_ERROR_INVALID_TARGET);
    }
    ESP_LOGI(TAG, "Connected to ESP32-C6");

    for (size_t i = 0; i < sizeof(IMAGES) / sizeof(IMAGES[0]); i++) {
        err = flash_image(&loader, &IMAGES[i]);
        if (err != ESP_LOADER_SUCCESS) {
            fail(IMAGES[i].name, err);
        }
    }

    esp_loader_reset_target(&loader);
    esp_loader_deinit(&loader);

    ESP_LOGI(TAG, "C6_PROVISION_OK: ESP-Hosted installed on the ESP32-C6");
    ESP_LOGI(TAG, "C6_PROVISION_OK: restore the P4 firmware with tools/flash-all.sh --no-c6");
    while (true) {
        vTaskDelay(pdMS_TO_TICKS(2000));
        ESP_LOGI(TAG, "C6_PROVISION_OK: done, waiting for the P4 firmware");
    }
}
