get_filename_component(lvgl_name "$ENV{LVGL_DIR}" NAME)
idf_component_register(SRCS "keypad.c" "app.c" "board.c" "touch.c" "remote.c" "control.c"
  INCLUDE_DIRS "." REQUIRES ${lvgl_name} esp_lcd esp_driver_spi esp_driver_i2c esp_driver_gpio
  esp_wifi esp_netif esp_event esp_timer esp_http_client nvs_flash json)

set(font_python "$ENV{DX_FONT_PYTHON}")
if(NOT font_python)
    set(font_python python3)
endif()
set(labels "${CMAKE_CURRENT_LIST_DIR}/../../../src/i18n/pendant.json")
set(font "$ENV{LVGL_DIR}/scripts/built_in_font/DejaVuSans.ttf")
set(header "${CMAKE_CURRENT_BINARY_DIR}/labels.h")
add_custom_command(OUTPUT "${header}"
    COMMAND "${font_python}" "${CMAKE_CURRENT_LIST_DIR}/../labels.py" "${labels}" "${font}" "${header}"
    DEPENDS "${labels}" "${font}" "${CMAKE_CURRENT_LIST_DIR}/../labels.py" VERBATIM)
target_sources(${COMPONENT_LIB} PRIVATE "${header}")
target_include_directories(${COMPONENT_LIB} PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")
