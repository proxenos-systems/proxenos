#!/usr/bin/perl
# gortyn/6.5 advisory helper sampler (§4.1; CX-Q08, FB-Q17/19, never a gate).
# Polls `pgrep -lf` for the helper's argv every 20 ms with HiRes host stamps. It is a script
# FILE and pgrep is exec'd without a shell, so no process of the rig carries the pattern in
# its argv. Its named end: SIGTERM/SIGINT from the rig's trap, or <max_secs>.
#   sampler.pl <out> <max_secs>
use strict;
use warnings;
use Time::HiRes qw(time sleep clock_gettime CLOCK_MONOTONIC);

my ($out, $max) = @ARGV;
die "usage: sampler.pl <out> <max_secs>\n" unless defined $out && defined $max;
my $pattern = '/proxenos-approval sign ';
open(my $fh, '>>', $out) or die "open $out: $!";
select((select($fh), $| = 1)[0]);
my $stop = 0;
$SIG{TERM} = $SIG{INT} = sub { $stop = 1 };
my $t0 = clock_gettime(CLOCK_MONOTONIC);
my ($n, $lines) = (0, 0);
printf $fh "# sampler start wall=%.6f mono=%.6f max=%ds period=20ms pid=%d\n", time, $t0, $max, $$;
while (!$stop) {
    my $m = clock_gettime(CLOCK_MONOTONIC);
    last if $m - $t0 > $max;
    my $w = time;
    if (open(my $p, '-|', 'pgrep', '-lf', $pattern)) {
        while (my $l = <$p>) {
            chomp $l;
            printf $fh "%.6f %.6f %s\n", $w, $m, $l;
            $lines++;
        }
        close $p;
    }
    $n++;
    my $d = $t0 + $n * 0.020 - clock_gettime(CLOCK_MONOTONIC);
    sleep($d) if $d > 0;
}
printf $fh "# sampler end wall=%.6f mono=%.6f samples=%d lines=%d end=%s\n",
    time, clock_gettime(CLOCK_MONOTONIC), $n, $lines, $stop ? 'signal' : 'max';
