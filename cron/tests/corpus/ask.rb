# What fugit makes of cron lines: whether each can be read, and the next times after each of some moments. usage: cron_corpus.rb < lines of JSON [line, [seconds, …]]
require 'json'; require 'fugit'
class Object; def presence = self unless method_defined?(:presence); end
STDIN.each_line do |l|
  line, froms = JSON.parse(l)
  cron = begin Fugit::Cron.parse(line) rescue "raises #{$!.class}" end
  if cron.is_a?(String) || cron.nil? then puts JSON.generate([line, cron, []]); next end
  nexts = froms.map { |f| begin cron.next_time(Time.at(f).utc).to_i rescue "raises #{$!.class}" end }
  puts JSON.generate([line, cron.to_cron_s, froms.zip(nexts)])
end
