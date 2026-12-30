cmake_minimum_required(VERSION 3.20)
project(check LANGUAGES CXX)
add_executable(reader reader.cpp)
target_link_libraries(reader PRIVATE mfplat mfreadwrite mfuuid ole32)
