# Only the bootloader of this project is used, see README.md.
cmake_minimum_required(VERSION 3.22)
set(COMPONENTS main)
include($ENV{IDF_PATH}/tools/cmake/project.cmake)
project(evolos-bootloader)
