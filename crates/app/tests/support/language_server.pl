#!/usr/bin/perl
# A language server of the tests, in the place of the one of TypeScript 7: it says what the file of answers has for a
# question. A key of the file is the method, the method and the name of the file, or these and the place:
# `textDocument/references a.ts 0:13`. `{root}` in an answer is the URI of the project. What it is asked it writes to the
# file `asked` beside the answers, what it is told to `asked.told`, a JSON on each line. A question without an answer gets
# `null`.
use strict;
use warnings;
use JSON::PP;

my ($answers, $asked) = @ARGV;
my $root = '';
binmode STDIN;
binmode STDOUT;
$| = 1;

while (1) {
    my $length;
    while (defined(my $line = <STDIN>)) {
        $line =~ s/\r?\n$//;
        last if $line eq '';
        $length = $1 if $line =~ /^Content-Length:\s*(\d+)/i;
    }
    exit 0 unless defined $length;
    my $body = '';
    while (length($body) < $length) {
        read(STDIN, $body, $length - length($body), length($body)) or exit 0;
    }
    my $message = decode_json($body);
    my $method = $message->{method};
    exit 0 if defined $method && $method eq 'exit';
    if (defined $method && !defined $message->{id}) {
        open(my $log, '>>', "$asked.told") or die;
        print $log encode_json($message) . "\n";
        close($log);
    }
    next unless defined $method && defined $message->{id};
    my $params = ref $message->{params} eq 'HASH' ? $message->{params} : {};
    my $result;
    if ($method eq 'initialize') {
        $root = $params->{rootUri};
        $result = {
            capabilities => {
                positionEncoding => 'utf-16',
                textDocumentSync => {
                    openClose => JSON::PP::true,
                    change => 2,
                    save => JSON::PP::true,
                },
                diagnosticProvider => {
                    interFileDependencies => JSON::PP::true,
                    workspaceDiagnostics => JSON::PP::false,
                },
            },
        };
    } else {
        my @keys = ($method);
        if (my $uri = $params->{textDocument}{uri}) {
            my ($name) = $uri =~ m{([^/]+)$};
            unshift @keys, "$method $name";
            my $place = $params->{position};
            unshift @keys, "$method $name $place->{line}:$place->{character}" if $place;
        }
        open(my $log, '>>', $asked) or die;
        print $log "$keys[0]\n";
        close($log);
        open(my $file, '<', $answers) or die;
        my $text = do { local $/; <$file> };
        close($file);
        $text =~ s/\{root\}/$root/g;
        my $known = decode_json($text);
        my ($key) = grep { exists $known->{$_} } @keys;
        $result = $known->{$key} if defined $key;
    }
    my $answer = encode_json({jsonrpc => '2.0', id => $message->{id}, result => $result});
    print "Content-Length: " . length($answer) . "\r\n\r\n" . $answer;
}
