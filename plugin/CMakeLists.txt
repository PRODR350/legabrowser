cmake_minimum_required(VERSION 3.22)
set(LEGABROWSER_VERSION "0.1.0" CACHE STRING "Version de LegaBrowser")
project(LegaBrowserPlugin VERSION ${LEGABROWSER_VERSION} LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

set(JUCE_DIR_PATH "C:/JUCE" CACHE PATH "Sources de JUCE")
set(WEBVIEW2_VERSION "1.0.3719.77" CACHE STRING "Paquet NuGet Microsoft.Web.WebView2")
# FindWebView2 de JUCE attend la disposition PackageManagement ; celle de .nuget a un niveau de plus.
set(JUCE_WEBVIEW2_PACKAGE_LOCATION "$ENV{USERPROFILE}/.nuget/packages" CACHE PATH "")
file(TO_CMAKE_PATH "${JUCE_WEBVIEW2_PACKAGE_LOCATION}/microsoft.web.webview2/${WEBVIEW2_VERSION}" webview2_root)
set(WebView2_root_dir "${webview2_root}" CACHE PATH "")

add_subdirectory("${JUCE_DIR_PATH}" juce EXCLUDE_FROM_ALL)

juce_add_plugin(LegaBrowserPlugin
    COMPANY_NAME "LegaRecords"
    PLUGIN_MANUFACTURER_CODE Lega
    PLUGIN_CODE Lbrw
    FORMATS VST3
    PRODUCT_NAME "LegaBrowser"
    BUNDLE_ID com.legarecords.legabrowser
    IS_SYNTH TRUE
    NEEDS_MIDI_INPUT TRUE
    NEEDS_MIDI_OUTPUT TRUE
    VST3_CATEGORIES Instrument
    EDITOR_WANTS_KEYBOARD_FOCUS TRUE
    COPY_PLUGIN_AFTER_BUILD FALSE
    NEEDS_WEB_BROWSER TRUE
    NEEDS_WEBVIEW2 TRUE)

juce_add_binary_data(LegaBrowserAssets SOURCES src/bridge.js)

set(sources src/Files.cpp src/Chords.cpp src/Processor.cpp src/Editor.cpp)
set(definitions
    JUCE_WEB_BROWSER=1
    JUCE_USE_WIN_WEBVIEW2_WITH_STATIC_LINKING=1
    JUCE_USE_CURL=0
    JUCE_VST3_CAN_REPLACE_VST2=0)

target_sources(LegaBrowserPlugin PRIVATE ${sources})
target_compile_definitions(LegaBrowserPlugin PUBLIC ${definitions})
target_compile_options(LegaBrowserPlugin PUBLIC /utf-8)
target_link_libraries(LegaBrowserPlugin
    PRIVATE LegaBrowserAssets juce::juce_audio_utils juce::juce_gui_extra
    PUBLIC juce::juce_recommended_config_flags juce::juce_recommended_warning_flags)

# Essais sans fenêtre : fichiers, tempo, et chargement du .vst3 comme le ferait un DAW.
juce_add_console_app(LegaBrowserTests NEEDS_WEB_BROWSER TRUE NEEDS_WEBVIEW2 TRUE)
target_sources(LegaBrowserTests PRIVATE ${sources} test/Tests.cpp)
target_compile_definitions(LegaBrowserTests PRIVATE ${definitions} JUCE_PLUGINHOST_VST3=1 JucePlugin_Name="LegaBrowser")
target_compile_options(LegaBrowserTests PRIVATE /utf-8)
target_link_libraries(LegaBrowserTests
    PRIVATE LegaBrowserAssets juce::juce_audio_utils juce::juce_gui_extra juce::juce_recommended_config_flags)
