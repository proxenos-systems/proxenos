#!/usr/bin/perl
# One paired host sample: HiRes wall and monotonic.
use Time::HiRes qw(time clock_gettime CLOCK_MONOTONIC);
printf "%.6f %.6f\n", time, clock_gettime(CLOCK_MONOTONIC);
