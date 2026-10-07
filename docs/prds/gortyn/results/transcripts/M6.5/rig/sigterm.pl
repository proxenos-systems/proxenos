#!/usr/bin/perl
# gortyn/6.5 graceful SIGTERM with brackets (§4.1 completion procedure; §4.3 the trigger, CX-Q11/25).
# ONE process: monotonic m_lo, HiRes s_lo, kill TERM <pid> (must succeed), HiRes s_hi, monotonic m_hi.
# Then polls the pid at a nominal 50 ms (actual poll times archived) and watches the daemon log
# from <offset> for the OLD instance's "shutdown complete" (c_seen on the monotonic clock), until
# both are observed or 120 s pass (its named end). Never escalates to SIGKILL.
#   sigterm.pl <pid> <logfile> <offset> <out.json> [polls.tsv]
use strict;
use warnings;
use Time::HiRes qw(time sleep clock_gettime CLOCK_MONOTONIC);

my ($pid, $logf, $off, $out, $polls) = @ARGV;
die "usage\n" unless defined $out;
sub mono { sprintf('%.6f', clock_gettime(CLOCK_MONOTONIC)) }
sub tw { sprintf('%.6f', time) }
my %r = (pid => $pid + 0, log_offset => $off + 0);
$r{pair_before} = [tw(), mono()];
$r{m_lo} = mono();
$r{s_lo} = tw();
my $sent = kill('TERM', $pid);
$r{s_hi} = tw();
$r{m_hi} = mono();
$r{pair_after} = [tw(), mono()];
$r{send_ok} = $sent ? \1 : \0;
$r{bracket_wall_s} = sprintf('%.6f', $r{s_hi} - $r{s_lo});
$r{bracket_mono_s} = sprintf('%.6f', $r{m_hi} - $r{m_lo});
my $pf;
if ($polls) { open($pf, '>', $polls) or die; select((select($pf), $| = 1)[0]); print $pf "mono\twall\talive\n" }
if (!$sent) { $r{error} = "kill TERM $pid failed: $!"; dump_out(); exit 2 }

my ($buf, $pos) = ('', $off);
my @events;
my $deadline = $r{m_lo} + 120;
my $n = 0;
while (1) {
    my $m = mono();
    my $w = tw();
    my $alive = kill(0, $pid) ? 1 : 0;
    print $pf "$m\t$w\t$alive\n" if $pf;
    if ($alive) { $r{last_live_mono} = $m; $r{last_live_wall} = $w }
    elsif (!defined $r{first_gone_mono}) { $r{first_gone_mono} = $m; $r{first_gone_wall} = $w }
    if (open(my $lf, '<', $logf)) {
        seek($lf, $pos, 0);
        local $/;
        my $chunk = <$lf> // '';
        $pos += length $chunk;
        close $lf;
        $buf .= $chunk;
        while ($buf =~ s/^([^\n]*)\n//) {
            my $line = $1;
            $line =~ s/\e\[[0-9;]*m//g;
            my ($ts) = $line =~ /^(\S+Z)\s/;
            for my $pat ('shutdown signal received', 'drain timeout', 'shutdown complete', 'runtime approval: posture', 'macOS guest image unpacked') {
                next unless index($line, $pat) >= 0;
                push @events, { pattern => $pat, seen_mono => $m, seen_wall => $w, log_ts => $ts, line => substr($line, 0, 600) };
                if ($pat eq 'shutdown complete' && !defined $r{c_seen_mono}) {
                    $r{c_seen_mono} = $m; $r{c_seen_wall} = $w; $r{complete_log_ts} = $ts;
                    $r{complete_line} = substr($line, 0, 300);
                }
                if ($pat eq 'runtime approval: posture' && !defined $r{replacement_first_line_mono}) {
                    $r{replacement_first_line_mono} = $m;
                    $r{replacement_before_complete} = defined $r{c_seen_mono} ? \0 : \1;
                }
            }
        }
    }
    last if defined $r{first_gone_mono} && defined $r{c_seen_mono};
    last if $m > $deadline;
    $n++;
    my $d = $r{m_lo} + $n * 0.050 - mono();
    sleep($d) if $d > 0;
}
$r{events} = \@events;
$r{complete} = (defined $r{first_gone_mono} && defined $r{c_seen_mono}) ? \1 : \0;
if (defined $r{c_seen_mono}) { $r{U_complete_s} = sprintf('%.6f', $r{c_seen_mono} - $r{m_lo}) }
if (defined $r{first_gone_mono}) {
    my $lo = ($r{last_live_mono} // $r{m_hi}) - $r{m_hi};
    $r{exit_poll_interval_s} = [sprintf('%.6f', $lo < 0 ? 0 : $lo), sprintf('%.6f', $r{first_gone_mono} - $r{m_lo})];
}
$r{drain_timeout_warn} = (grep { $_->{pattern} eq 'drain timeout' } @events) ? \1 : \0;
dump_out();
exit(${ $r{complete} } ? 0 : 3);

sub dump_out {
    open(my $o, '>', $out) or die;
    print $o to_json(\%r), "\n";
    close $o;
}
sub to_json {
    my ($v) = @_;
    if (ref $v eq 'HASH') { return '{' . join(',', map { qq("$_":) . to_json($v->{$_}) } sort keys %$v) . '}' }
    if (ref $v eq 'ARRAY') { return '[' . join(',', map { to_json($_) } @$v) . ']' }
    if (ref $v eq 'SCALAR') { return $$v ? 'true' : 'false' }
    return 'null' unless defined $v;
    return $v if $v =~ /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][-+]?\d+)?$/;
    (my $s = $v) =~ s/(["\\])/\\$1/g;
    $s =~ s/\n/\\n/g; $s =~ s/\t/\\t/g; $s =~ s/([\x00-\x1f])/sprintf('\\u%04x', ord $1)/ge;
    return qq("$s");
}
