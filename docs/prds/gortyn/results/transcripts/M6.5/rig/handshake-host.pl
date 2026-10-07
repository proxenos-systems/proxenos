#!/usr/bin/perl
# gortyn/6.5 guest-first clock handshake, host side (§4.0; FB-Q21, FB-Q26).
# Waits for <hsdir>/hello (the guest is polling), then runs <rounds> rounds: stamp host_send,
# create ping-<k> atomically, poll pong-<k> at 1 ms, stamp host_receive, read the guest's sample.
# Each round gives an offset INTERVAL theta = guest - host in [g - recv, g - send] (no symmetric-
# delay assumption); its RTT bounds that round's host->guest visibility from above only.
#   handshake-host.pl <hsdir> <out.tsv> <launch_pid> [rounds=10] [hello_timeout_s=900]
# Ends when the rounds finish, the launch process exits, or the timeouts expire (its named end).
use strict;
use warnings;
use Time::HiRes qw(time sleep clock_gettime CLOCK_MONOTONIC);

my ($dir, $out, $lpid, $rounds, $hello_to) = @ARGV;
die "usage\n" unless defined $lpid;
$rounds //= 10;
$hello_to //= 900;
open(my $fh, '>>', $out) or die "open $out: $!";
select((select($fh), $| = 1)[0]);
sub mono { clock_gettime(CLOCK_MONOTONIC) }
my $start = mono();
printf $fh "# handshake host start wall=%.6f mono=%.6f dir=%s launch_pid=%d\n", time, $start, $dir, $lpid;

my $seen;
while (1) {
    if (-e "$dir/hello") { $seen = mono(); last }
    if (!kill(0, $lpid)) { printf $fh "# launch exited before hello wall=%.6f\n", time; exit 3 }
    if (mono() - $start > $hello_to) { printf $fh "# hello timeout after %ds\n", $hello_to; exit 4 }
    sleep 0.005;
}
open(my $h, '<', "$dir/hello") or die;
my $hl = <$h> // '';
chomp $hl;
close $h;
printf $fh "# hello seen wall=%.6f mono=%.6f since_start=%.3f guest=[%s]\n", time, $seen, $seen - $start, $hl;
print $fh join("\t", qw(round send_wall send_mono recv_wall recv_mono guest_wall guest_mono rtt lo hi)), "\n";

my ($best, @rtt);
for my $k (1 .. $rounds) {
    my $sw = time;
    my $sm = mono();
    open(my $p, '>', "$dir/ping-$k.tmp") or die;
    printf $p "%.6f %.6f\n", $sw, $sm;
    close $p;
    rename("$dir/ping-$k.tmp", "$dir/ping-$k") or die;
    my ($rw, $rm);
    while (1) {
        if (-e "$dir/pong-$k") { $rw = time; $rm = mono(); last }
        if (!kill(0, $lpid)) { printf $fh "# launch exited in round %d\n", $k; exit 3 }
        if (mono() - $sm > 60) { printf $fh "# round %d: no pong in 60 s\n", $k; exit 5 }
        sleep 0.001;
    }
    open(my $g, '<', "$dir/pong-$k") or die;
    my $gl = <$g> // '';
    close $g;
    my ($gw, $gm) = split ' ', $gl;
    my ($lo, $hi) = ($gw - $rw, $gw - $sw);
    my $r = $rw - $sw;
    push @rtt, $r;
    printf $fh "%d\t%.6f\t%.6f\t%.6f\t%.6f\t%s\t%s\t%.6f\t%.6f\t%.6f\n", $k, $sw, $sm, $rw, $rm, $gw, $gm, $r, $lo, $hi;
    $best = [$k, $lo, $hi, $r] if !defined $best || $r < $best->[3];
}
my ($mx) = sort { $b <=> $a } @rtt;
printf $fh "# summary rounds=%d u=%.6f narrowest=%d offset_interval=[%.6f,%.6f] max_rtt=%.6f all_rtt_le_2s=%s done_wall=%.6f done_mono=%.6f\n",
    $rounds, $best->[3] / 2, $best->[0], $best->[1], $best->[2], $mx, ($mx <= 2 ? 'yes' : 'no'), time, mono();
