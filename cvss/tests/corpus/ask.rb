# What cvss-suite answers for vectors drawn at random (with a seed) and for those at the edges, one JSON line each.
$LOAD_PATH.unshift(File.join(ARGV[0], 'lib'))
require 'cvss_suite'
require 'json'
draw = Random.new(20_261_229)
one = ->(values) { values[draw.rand(values.length)] }
said = lambda do |metrics, sep = '/'|
  metrics.map { |name, values| "#{name}:#{one.(values)}" }.join(sep)
end
base2 = { 'AV' => %w[L A N], 'AC' => %w[H M L], 'Au' => %w[M S N], 'C' => %w[N P C], 'I' => %w[N P C], 'A' => %w[N P C] }
later2 = { 'E' => %w[ND U POC F H], 'RL' => %w[ND OF TF W U], 'RC' => %w[ND UC UR C] }
around2 = { 'CDP' => %w[N L LM MH H ND], 'TD' => %w[N L M H ND], 'CR' => %w[L M H ND], 'IR' => %w[L M H ND], 'AR' => %w[L M H ND] }
base3 = { 'AV' => %w[N A L P], 'AC' => %w[L H], 'PR' => %w[N L H], 'UI' => %w[N R], 'S' => %w[U C], 'C' => %w[N L H], 'I' => %w[N L H], 'A' => %w[N L H] }
later3 = { 'E' => %w[X U P F H], 'RL' => %w[X O T W U], 'RC' => %w[X U R C] }
around3 = { 'CR' => %w[X L M H], 'IR' => %w[X L M H], 'AR' => %w[X L M H], 'MAV' => %w[X N A L P], 'MAC' => %w[X L H], 'MPR' => %w[X N L H], 'MUI' => %w[X N R], 'MS' => %w[X U C], 'MC' => %w[X N L H], 'MI' => %w[X N L H], 'MA' => %w[X N L H] }
base4 = { 'AV' => %w[N A L P], 'AC' => %w[L H], 'AT' => %w[N P], 'PR' => %w[N L H], 'UI' => %w[N P A], 'VC' => %w[H L N], 'VI' => %w[H L N], 'VA' => %w[H L N], 'SC' => %w[H L N], 'SI' => %w[H L N], 'SA' => %w[H L N] }
later4 = { 'E' => %w[X A P U] }
around4 = { 'CR' => %w[X H M L], 'IR' => %w[X H M L], 'AR' => %w[X H M L], 'MAV' => %w[X N A L P], 'MAC' => %w[X L H], 'MAT' => %w[X N P], 'MPR' => %w[X N L H], 'MUI' => %w[X N P A], 'MVC' => %w[X H L N], 'MVI' => %w[X H L N], 'MVA' => %w[X H L N], 'MSC' => %w[X H L N], 'MSI' => %w[X S H L N], 'MSA' => %w[X S H L N] }
beside4 = { 'S' => %w[X N P], 'AU' => %w[X N Y], 'R' => %w[X A U I], 'V' => %w[X D C], 'RE' => %w[X L M H], 'U' => %w[X Clear Green Amber Red] }
all = []
120.times { all << said.(base2) }
60.times { all << said.(base2.merge(later2)) }
60.times { all << said.(base2.merge(around2)) }
60.times { all << said.(base2.merge(later2).merge(around2)) }
%w[3.0 3.1].each do |version|
  160.times { all << "CVSS:#{version}/#{said.(base3)}" }
  80.times { all << "CVSS:#{version}/#{said.(base3.merge(later3))}" }
  120.times { all << "CVSS:#{version}/#{said.(base3.merge(later3).merge(around3))}" }
  40.times { all << "CVSS:#{version}/#{said.(base3.merge(around3.select { draw.rand < 0.4 }).to_a.shuffle(random: draw))}" }
end
300.times { all << "CVSS:4.0/#{said.(base4)}" }
80.times { all << "CVSS:4.0/#{said.(base4.merge(later4))}" }
300.times { all << "CVSS:4.0/#{said.(base4.merge(later4).merge(around4))}" }
80.times { all << "CVSS:4.0/#{said.(base4.merge(later4).merge(around4.select { draw.rand < 0.3 }).merge(beside4.select { draw.rand < 0.5 }))}" }
v2 = 'AV:N/AC:L/Au:N/C:P/I:P/A:P'
v3 = 'AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H'
v4 = 'AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:N/SI:N/SA:N'
all += ["(#{v2})", "(#{v2}", "((#{v2}))", "#{v2}/", "#{v2}/E:H", "#{v2}/X:Y", 'AC:L/AV:N/Au:N/C:P/I:P/A:P', 'AV:N/Au:N/AC:L/C:P/I:P/A:P', "#{v2}/CDP:H/TD:H/CR:M/IR:M/AR:H", 'AV:N/AC:L/Au:N/C:P/I:P', 'AV:N/AC:L/Au:N/C:P/I:P/A:X', "#{v2}/A:P", '',
        'nothing', "CVSS:3.2/#{v3}", "CVSS:3.1#{v3}", 'CVSS:3.1/', "CVSS:3.1/#{v3}/", "CVSS:3.1/#{v3}/E:", "CVSS:3.1/#{v3}/E:Q", "CVSS:3.1/#{v3}/E:H/E:H", "CVSS:3.1/#{v3}/FOO:1", "cvss:3.1/#{v3}", "CVSS:3.1/av:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H",
        'CVSS:3.1/AC:L/AV:N/PR:N/UI:N/S:U/A:H/I:H/C:H', "CVSS:3.0/#{v3}/MS:C", "CVSS:3.1/#{v3}/MS:C/MPR:L", "CVSS:3.1/#{v3} ", " CVSS:3.1/#{v3}", "CVSS:3.1/#{v3}/E", "CVSS:3.1/AV:N:Z/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H",
        "CVSS:4.0/#{v4}/FOO:1", "CVSS:4.0/#{v4}/E:Q", "CVSS:4.0/#{v4}/E:A/E:A", "CVSS:4.0/#{v4}/U:Red", "CVSS:4.0/#{v4}/MSI:S", "CVSS:4.0/#{v4}/MSI:Q", "CVSS:4.0/#{v4}/CR:Q", "CVSS:4.0/#{v4}/MAV:Q", 'CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:N/VI:N/VA:N/SC:N/SI:N/SA:N',
        'CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:N/SI:N', "CVSS:4.0/#{v4}/"]
all.uniq.each do |vector|
  told = { vector: vector }
  begin
    cvss = CvssSuite.new(vector)
    told[:version] = cvss.version.to_f
    told[:overall] = cvss.overall_score
    told[:base] = cvss.respond_to?(:base_score) ? cvss.base_score : cvss.overall_score
    told[:severity] = cvss.severity
  rescue StandardError => e
    told = { vector: vector, error: e.class.name }
  end
  puts JSON.generate(told)
end
