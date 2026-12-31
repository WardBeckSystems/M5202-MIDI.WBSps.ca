# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
# The second implementation of the conformance run: JUCE's midi_ci. JUCE is not part of this repository; it keeps its
# own licence. Give its folder with -DJUCE_DIRECTORY=...
cmake_minimum_required(VERSION 3.22)
project(midi_conformance VERSION 1.0.0 LANGUAGES C CXX)
set(JUCE_DIRECTORY "" CACHE PATH "A clone of https://github.com/juce-framework/JUCE (tested: 8.0.6)")
add_subdirectory(${JUCE_DIRECTORY} juce EXCLUDE_FROM_ALL)
juce_add_console_app(midi_conformance)
target_sources(midi_conformance PRIVATE conformance.cpp)
target_compile_features(midi_conformance PRIVATE cxx_std_17)
target_compile_definitions(midi_conformance PRIVATE JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0)
target_link_libraries(midi_conformance PRIVATE juce::juce_midi_ci juce::juce_events juce::juce_recommended_config_flags)
