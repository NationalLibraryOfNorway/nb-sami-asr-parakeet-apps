cmake_minimum_required(VERSION 3.18)
project(sami_bridge LANGUAGES C CXX)

set(PARAKEET_DIR "" CACHE PATH "Pinned parakeet.cpp with its ggml submodule")
if(NOT EXISTS "${PARAKEET_DIR}/third_party/ggml/CMakeLists.txt")
    message(FATAL_ERROR "Set PARAKEET_DIR to the prepared parakeet.cpp source directory")
endif()
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

# Keep the same static CPU backend on desktop and phones. In particular, avoid
# OpenMP, dynamic backend discovery and machine-specific instructions.
foreach(flag BUILD_SHARED_LIBS GGML_NATIVE GGML_BLAS GGML_OPENMP
             GGML_CCACHE GGML_BACKEND_DL PARAKEET_BUILD_CLI
             PARAKEET_BUILD_SERVER PARAKEET_BUILD_TESTS PARAKEET_SHARED
             PARAKEET_WITH_CED PARAKEET_WITH_VOICEDETECT)
    set(${flag} OFF CACHE BOOL "" FORCE)
endforeach()
add_subdirectory("${PARAKEET_DIR}" parakeet EXCLUDE_FROM_ALL)
# Upstream uses CMAKE_SOURCE_DIR for these includes when built standalone.
foreach(lib parakeet dr_wav_impl)
    target_include_directories(${lib} PRIVATE "${PARAKEET_DIR}/third_party")
endforeach()

# These two models use GGML's Q5_K and Q8_0 kernels. Opt out of upstream's
# unrelated ternary vector code, which needs AVX-512 target attributes or
# ARMv8.2 dot-product flags that some cross-compilers reject.
set_source_files_properties("${PARAKEET_DIR}/src/ternary_kernels_x86.cpp"
    "${PARAKEET_DIR}/src/ternary_kernels_neon.cpp"
    TARGET_DIRECTORY parakeet PROPERTIES HEADER_FILE_ONLY TRUE)
target_sources(parakeet PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/portable_ternary.cpp")
if(MINGW)
    # ggml strips this prefix on all Win32 builds, but rustc looks for lib*.a.
    set_target_properties(ggml ggml-cpu ggml-base PROPERTIES PREFIX "lib")
endif()

add_library(sami_bridge STATIC bridge.cpp)
target_include_directories(sami_bridge PRIVATE "${PARAKEET_DIR}/src")
target_link_libraries(sami_bridge PRIVATE parakeet)
if(MSVC)
    target_compile_options(sami_bridge PRIVATE /utf-8)
    target_compile_options(parakeet PRIVATE /utf-8)
endif()
foreach(lib sami_bridge parakeet ggml ggml-cpu ggml-base)
    install(FILES "$<TARGET_FILE:${lib}>" DESTINATION lib)
endforeach()

option(SAMI_TEST_NATIVE "Build a smoke test with the real GGUFs" OFF)
if(SAMI_TEST_NATIVE)
    add_executable(sami_smoke smoke.cpp)
    target_include_directories(sami_smoke PRIVATE "${PARAKEET_DIR}/src")
    target_link_libraries(sami_smoke PRIVATE sami_bridge)
endif()
