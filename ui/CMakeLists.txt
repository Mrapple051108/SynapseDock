cmake_minimum_required(VERSION 3.22)
project(SynapseDock VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTORCC ON)

if(NOT DEFINED RUST_TARGET_DIR)
    set(RUST_TARGET_DIR "${CMAKE_SOURCE_DIR}/../target/release")
endif()

find_package(Qt6 REQUIRED COMPONENTS Core Gui Widgets Quick QuickControls2 ShaderTools)

if(COMMAND qt_policy)
    qt_policy(SET QTP0001 NEW)
    qt_policy(SET QTP0004 NEW)
endif()

set_source_files_properties(qml/Theme.qml PROPERTIES
    QT_QML_SINGLETON_TYPE TRUE
)

set_source_files_properties(resources/app.rc PROPERTIES
    OBJECT_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/assets/app_icon.ico"
)

qt_add_executable(agent-manage-gui WIN32
    src/main.cpp
    src/CoreBridge.h
    src/CoreBridge.cpp
    src/PlatformIconProvider.h
    src/PlatformIconProvider.cpp
    src/WinBackdrop.h
    src/WinBackdrop.cpp
    resources/app.rc
)

qt_add_qml_module(agent-manage-gui
    URI AgentManage
    VERSION 1.0
    QML_FILES
        qml/Theme.qml
        qml/Main.qml
        qml/components/GlassCard.qml
        qml/components/AppLogo.qml
        qml/components/PlatformBadge.qml
        qml/components/SoftButton.qml
        qml/components/SoftSwitch.qml
        qml/components/ConflictDialog.qml
        qml/components/MarkdownViewer.qml
        qml/components/IconGlyph.qml
        qml/components/IconButton.qml
        qml/components/CollapsibleSection.qml
        qml/components/FrostedModal.qml
        qml/components/AmbientBackground.qml
        qml/components/LiquidGlassOverlay.qml
        qml/components/PersonalizationModal.qml
        qml/components/QuotaChart.qml
        qml/components/PieChart.qml
        qml/components/PromptPositionOverlay.qml
        qml/components/SegmentedControl.qml
        qml/components/RagClusterCanvas.qml
        qml/components/RagSecurityModal.qml
        qml/views/SkillsView.qml
        qml/views/PromptPersonaView.qml
        qml/views/QuotaView.qml
        qml/views/RagView.qml
)

qt_add_shaders(agent-manage-gui "agent_manage_shaders"
    PREFIX "/shaders"
    BASE "shaders"
    FILES
        shaders/liquid_lens.frag
)

qt_add_resources(agent-manage-gui "agent_manage_assets"
    PREFIX "/assets"
    BASE "assets"
    FILES
        assets/app_icon_64.png
        assets/app_icon_256.png
)

target_include_directories(agent-manage-gui PRIVATE
    "${CMAKE_SOURCE_DIR}/../crates/core/include"
    "${CMAKE_SOURCE_DIR}/src"
)

target_link_libraries(agent-manage-gui PRIVATE
    Qt6::Core
    Qt6::Gui
    Qt6::Widgets
    Qt6::Quick
    Qt6::QuickControls2
    dwmapi
    user32
    "${RUST_TARGET_DIR}/agent_manage_core.dll.lib"
)

add_custom_command(TARGET agent-manage-gui POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
        "${RUST_TARGET_DIR}/agent_manage_core.dll"
        "$<TARGET_FILE_DIR:agent-manage-gui>/agent_manage_core.dll"
)
