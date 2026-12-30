# archbuilder-model hata kodlarının iletileri. Tanımlayıcılar locales/en-US/archbuilder-model.ftl ile aynıdır.

ab-model-name-empty = Ad boş olamaz.
ab-model-name-taken = "{ $name }" adı burada zaten kullanılıyor. Adlar bir bina, arsa ya da proje içinde yinelenemez; büyük küçük harf ayrımı yapılmaz.
ab-model-parent-invalid = "{ $name }" uygun türde bir kapsayıcının içinde değil. Arsa projeye, bina arsaya; kat ve seviye binaya, duvar kata, kapı ve pencere ise duvara aittir.
ab-model-project-not-unique = Bir belgede yalnızca bir proje bulunur.
ab-model-level-invalid = "{ $name }" katının, aynı binaya ait ve kat seviyesi olarak işaretlenmiş kendi seviyesi olmalıdır.
ab-model-wall-too-short = "{ $name }" duvarının uzunluğu yok. Eksen çizgisi birbirinden en az bir milimetre uzakta iki farklı noktadan oluşmalıdır.
ab-model-level-below-walls = Kot oraya taşınamaz: "{ $name }" gibi { $count } elemanın üstü tabanının yukarısında kalmıyor. Önce o elemanları taşıyın ya da bağlantısını değiştirin.
ab-model-wall-top-invalid = "{ $name }" duvarının üstü tabanının üzerinde değil. Duvarı daha yüksek bir seviyeye bağlayın ya da bir yükseklik verin.
ab-model-insert-outside = "{ $name }", "{ $wall }" duvarına sığmıyor: açıklık, duvar boyunca köşelerden uzak, { $from } m ile { $to } m arasında olmalıdır.
ab-model-insert-too-tall = "{ $name }", "{ $wall }" duvarında çok yükseğe çıkıyor: açıklığın üstü { $top } m seviyesinin altında kalmalıdır.
ab-model-insert-overlap = "{ $name }", aynı duvardaki "{ $other }" ile çakışıyor. Taşıyın ya da daraltın.
ab-model-insert-operation = "{ $name }" { $operation } olarak çalışamaz: kapı tek ya da çift kanatla açılır, kayar, katlanır ya da pivot döner; pencere sabit, menteşeli, üstten menteşeli, alttan menteşeli, sürmeli, katlanır ya da pivot döner.
ab-model-insert-profile = "{ $name }" dış hattı kendini kesiyor, alanı yok ya da boşluğun genişlik ve yüksekliğinin dışına çıkıyor.
ab-model-insert-frame = "{ $name }" kasası net açıklık bırakmıyor. Açıklığı büyütün ya da kasa çubuklarını daraltın.
ab-model-sashes = "{ $name }" bölmeleri kasasına sığmıyor. Bölmeleri küçültün ya da tipi büyütün.
ab-model-insert-meets-wall = "{ $name }", bulunduğu duvarla orada birleşen ya da kesişen "{ $other }" duvarının içine açılırdı. O duvardan uzağa taşıyın.
ab-model-floor-malformed = "{ $name }" döşemesinin kullanılabilir bir sınırı yok: her halka izin verilen aralıkta en az üç nokta içermeli ve kenarları okunabilmeli.
ab-model-floor-edge-short = "{ $name }" döşemesinin bir milimetreden kısa bir kenarı var. Noktaları birbirinden uzaklaştırın ya da birini silin.
ab-model-floor-self-intersecting = "{ $name }" döşemesinin sınırı kendini kesiyor ya da kendine değiyor. Kenarlar kesişmeyecek biçimde yeniden çizin.
ab-model-floor-area = "{ $name }" döşemesinin kullanılabilir bir alanı yok. Dış sınır en az 1 cm² ve en çok 1 000 km² kapsamalı.
ab-model-floor-hole-outside = "{ $name }" döşemesinin bir boşluğu dış sınırın içinde değil ya da sınıra değiyor. Boşluğu kenarlardan uzak tutun.
ab-model-floor-holes-overlap = "{ $name }" döşemesinin iki boşluğu çakışıyor ya da biri ötekinin içinde. Boşlukları birbirinden ayırın.
ab-model-wall-corner-open = "{ $name }" ile "{ $other }" duvarlarının uçları birbirine yakın ama birleşik değil: köşe açık.
ab-model-floor-edge-unsupported = "{ $name }" döşemesinin bir kenarı "{ $wall }" duvarını izliyor ama uçlarının ötesine taşıyor: duvar döşemeyi orada artık sınırlamıyor.

ab-model-room-unenclosed = "{ $name }" ({ $number }) mahalli kapalı bir duvar halkasının içinde değil: duvarları kapanana kadar alanı yok.
ab-model-room-redundant = "{ $name }" ({ $number }) mahalli bölgesini daha düşük numaralı bir mahal ile paylaşıyor; bölge o mahalde kalıyor: diğeri kaldırılana ya da bu mahal taşınana kadar bu mahallin alanı yok.
ab-model-room-number-duplicate = "{ $name }" mahallinin { $number } numarasını aynı kattaki başka bir mahal da kullanıyor.
ab-model-wall-overlap = "{ $name }" ile "{ $other }" üst üste duruyor. Mahaller ve döşemeler bunları tek duvar sayar; birini silin.
ab-model-stair-no-top = "{ $name }" merdiveninin tabanının üstünde varacağı bir seviye yok. Üste bir kat ekleyin ya da bir üst seviye seçin.
ab-model-stair-risers = "{ $name }" merdiveninin { $count } rıhtı olurdu; en az { $least }, en çok { $most } gerekir. En yüksek rıhtı ya da seviyeleri değiştirin.
ab-model-stair-malformed = "{ $name }" merdiveninin kaydı okunamıyor.
ab-model-stair-stride = "{ $name }" merdiveninin adım ölçüsü (iki rıht artı basamak) { $stride } m, { $low }–{ $high } m dışında: çıkması rahatsız olur.
ab-model-stair-opening-uncut = "{ $name }" merdiveninin boşluğu "{ $floor }" döşemesine ulaşıyor ama döşemeden kesilemiyor.
ab-model-stair-overlap = "{ $name }" ve "{ $other }" merdivenleri planda üst üste biniyor. Birini taşıyın.

ab-model-type-layer-count = Bir tipin 1 ile { $most } arasında katmanı olur; bunun { $count } katmanı var. Katman ekleyin ya da bazılarını silin.
ab-model-type-layer-thickness = { $layer }. katmanın kalınlığı 0'dan büyük ve en çok { $most } m olmalıdır. Kalınlığı olmayan tek katman membrandır.
ab-model-type-membrane-thickness = { $layer }. katman bir membrandır ve kalınlığı yoktur. Kalınlığını 0 yapın ya da başka bir işlev seçin.
ab-model-type-core = Çekirdekte en az bir katman olmalıdır: art arda gelen bir ya da daha çok katmanın Çekirdek sütununu işaretleyin.
ab-model-type-total = Katmanların toplamı { $total } mm; toplam { $least } mm ile { $most } mm arasında olmalıdır.
ab-model-type-mismatch = "{ $name }", { $field } değerinde tipiyle uyuşmuyor. Bu değer tipten gelir: tipi düzenleyin ya da başka bir tip seçin.
ab-model-type-operation = "{ $name }" tipi { $operation } olarak çalışamaz: kapı tek ya da çift kanatla açılır, kayar, katlanır ya da pivot döner; pencere sabit, menteşeli, üstten menteşeli, alttan menteşeli, sürmeli, katlanır ya da pivot döner.
ab-model-pinned = "{ $name }" sabitlenmiş. Değiştirmek için sabitlemesini kaldırın (UP).
ab-model-roof-malformed = "{ $name }" çatısı okunamıyor: okunabilir 3 ile 256 arasında kenarı olmalı.
ab-model-roof-footprint = "{ $name }" çatısının taban hattı basit bir döngü değil: kendini kesiyor, kendine değiyor veya bir milimetreden kısa bir kenarı var. Yeniden çizin ya da izlediği duvarları taşıyın.
ab-model-roof-outline = Saçak taşmalarıyla birlikte "{ $name }" çatısının dış hattı kendini kesiyor veya kendine değiyor. Oradaki taşmaları küçültün.
ab-model-roof-no-slope = "{ $name }" çatısının hiçbir kenarı eğim tanımlamıyor. En az bir kenara eğim verin.
ab-model-roof-collinear-slopes = "{ $name }" çatısının iki komşu kenarı ({ $x }, { $y }) yakınında aynı doğru üzerinde ve eğimleri farklı. Aynı eğimi verin veya aradaki noktayı kaldırın.
ab-model-roof-unclosed = "{ $name }" çatısı ({ $x }, { $y }) yakınında kesintisiz bir yüzeyle örtülemiyor: o bölüm yalnızca eğimsiz kenarlarla çevrili veya eğimsiz bir kenar içe dönük bir köşeye ulaşıyor. O kenara eğim verin.
ab-model-roof-degenerate = "{ $name }" çatısının yüzeyi ({ $x }, { $y }) yakınında güvenilir biçimde hesaplanamadı. Oradaki çok kısa veya neredeyse paralel kenarları kaldırın.
ab-model-roof-cut-conflict = "{ $name }" çatısının saçak kesimi ({ $x }, { $y }) yakınında basamak bırakıyor: çift kesimli uçları olan komşu saçaklar aynı yükseklikte bitmelidir. Aynı çıkma ve eğimi verin ya da çekül veya dik kesim kullanın.
ab-model-wall-attach-failed = "{ $name }" duvarı "{ $target }" altını izleyemiyor: bir bölümü onun dışında kalıyor veya alt yüzey duvarın tabanına iniyor. Bu değişene kadar kendi üst kotunu korur.
ab-model-wall-attach-target = "{ $name }" duvarının üstü yalnızca binasındaki bir çatıya veya döşemeye bağlanabilir.
ab-model-wall-shape-invalid = "{ $name }" duvarının biçimi katı oluşturmuyor: yay duvarın iç yüzünün yarıçapı en az 5 cm olmalı, eğimli duvar üstte kalınlığını korumalı ve yay duvar eğimlenemez.
ab-model-wall-profile-invalid = "{ $name }" duvarının profili kullanılamıyor: her halka en az üç nokta içermeli ve kenarları kesişmemeli, dış hat duvarın dikdörtgeni içinde, boşluklar dış hat içinde kalmalı.
ab-model-wall-profile-inserts = Profil, "{ $name }" duvarının { $count } kapı veya pencere boşluğunu duvarın dışında bırakır: { $inserts }.
ab-model-wall-shape-combination = "{ $name }" duvarında { $first } ile { $second } birleştirilemez.
ab-model-wall-band-invalid = "{ $name }" duvarının bir bandı duvara uymuyor: aralığı duvarın içinde kalmalı, genişliği ve derinliği sıfırdan büyük olmalı.
ab-model-wall-stack-invalid = "{ $name }" katmanlı duvar tipi oluşturulamıyor: { $reason ->
    [count] iki ile on altı arasında bölümü olmalı.
    [variable] tam olarak bir bölümün yüksekliği değişken olmalı.
    [kind] her bölüm, kendisi katmanlı olmayan temel bir duvar tipi olmalı.
    [thickness] her bölümün toplam kalınlığı aynı olmalı.
    *[other] bir bölüm kullanılamıyor.
}
ab-model-ceiling-malformed = "{ $name }" tavanının kullanılabilir bir sınırı yok: her halkanın izin verilen aralıkta en az üç noktası olmalı ve kenarları okunabilmeli.
ab-model-ceiling-boundary = "{ $name }" tavanının sınırı kullanılamıyor: bir halka kendini kesiyor ya da değiyor, bir kenar bir milimetreden kısa veya alan aralık dışında. Yeniden çizin.
ab-model-ceiling-edge-unsupported = "{ $name }" tavanının bir kenarı "{ $wall }" duvarını izliyor ama uçlarının ötesine geçiyor: duvar artık tavanı orada sınırlamıyor.
ab-model-opening-footprint = "{ $name }" izdüşümü kullanılamıyor: en az üç noktası olmalı, kendini kesmemeli ve alanı olmalı.
ab-model-opening-outside-host = "{ $name }" boşluğu, onu barındıran "{ $host }" elemanının dışına taşıyor: dışarıdaki kısım hiçbir şey kesmez.
ab-model-opening-roof-uncut = "{ $name }" çatısındaki şaft ve boşluklar kesilemedi: çatıyı tek parça bırakacak biçimde taşıyın ya da biçimlerini değiştirin.
ab-model-sheet-viewport-outside = "{ $name }" çizimi { $sheet } paftasının çerçevesini aşıyor: çizimi taşıyın, görünümü kırpın ya da daha küçük bir ölçek seçin.
ab-model-floor-slope = "{ $name }" döşemesinin eğimi 85°'den dik. Daha düşük bir eğim, daha uzun bir ok ya da daha küçük bir uç yüksekliği verin.
ab-model-ceiling-slope = "{ $name }" tavanının eğimi 85°'den dik. Daha düşük bir eğim, daha uzun bir ok ya da daha küçük bir uç yüksekliği verin.
ab-model-ceiling-range = "{ $name }" tavanının alt yüzü katın yüksekliğinin dışına çıkıyor: kotun altına ya da üstündeki kotun üzerine geçiyor. Eğim okunu taşıyın ya da eğimi azaltın.
ab-model-ceiling-range-element = "{ $name }" tavanının alt yüzü üstündeki "{ $over }" öğesinin içinden geçiyor. Tavanı ya da eğimi alçaltın.

ab-model-view-range = "{ $name }" plan görünümünün aralığı sırasız: görünüm derinliği alt sınırın üzerinde olamaz, alt sınır kesme yüksekliğinin altında, üst sınır ise üzerinde olmalıdır.
ab-model-graphics-invalid = "{ $name }" geçersiz: görünüm filtresi en az bir kategori ve okunabilir bir kural içerir, nesne stili bir kategori adlandırır, renk #rrggbb biçiminde yazılır.
ab-model-floor-edge-profile = "{ $name }" kenar elemanı için en az bir döşeme kenarı ve en az üç noktalı, kendini kesmeyen bir profil gerekir.
ab-model-floor-edge-orphan = "{ $name }" kenar elemanı, döşemesinde artık bulunmayan { $count } kenarı adlandırıyor. Kenarları yeniden seçin ya da elemanı silin.
ab-model-roof-extrusion-profile = "{ $name }" çatısının profili en az iki nokta, sıfır uzunlukta segment içermeyen ve her noktası sınırlar içinde olmalı.
ab-model-roof-extrusion-section = "{ $name }" çatısının kalınlığı profilinin kıvrımları için fazla büyük: kesiti kendini keserdi. Daha küçük bir kalınlık ya da daha yumuşak bir profil verin.
ab-model-roof-extrusion-span = "{ $name }" çatısının ekstrüzyonu 10 mm ile 500 m arasında olmalı.

ab-model-ramp-no-top = "{ $name }" rampasının tabanının üstünde varacağı bir seviye ve bir yükseklik farkı yok. Üste bir kat ekleyin, bir üst seviye seçin ya da yükseklik farkı verin.
ab-model-ramp-malformed = "{ $name }" rampası oluşturulamıyor: genişlik, uzunluk, sahanlık, kalınlık, dönüş ya da eğim geçerli değil, bir dönüş sahanlığına sığmıyor ya da çizim kendini kesiyor.
ab-model-ramp-slope = "{ $name }" rampasının eğimi % { $slope }; tipinin en büyük eğimi olan % { $max } değerini aşıyor. Rampayı uzatın ya da tipi değiştirin.
ab-model-ramp-top = "{ $name }" rampası varması gereken kottan { $off } mm farklı bitiyor: bir kolun kendi eğimi var. O eğimi ya da yükseklik farkını değiştirin.
ab-model-railing-malformed = "{ $name }" korkuluğu oluşturulamıyor: yolu iki farklı nokta gerektirir ve bağlı olduğu elemanın durması gerekir.
ab-model-railing-gap = "{ $name }" korkuluğunda baluster araları { $gap } mm; { $max } mm sınırını aşıyor. Daha küçük baluster aralığı kullanın.
ab-model-location-distant = { $count } öğe iç orijinden en çok { $distance } m uzakta ve { $limit } m'lik duyarlılık uzaklığını aşıyor; çizim ve seçim duyarlılığı düşer. Modeli ölçüm noktasına göre yerleştirin (Modeli Merkezle) ya da duyarlılık uzaklığını artırın.
ab-model-railing-balusters = "{ $name }" korkuluğu { $max } balusterden fazlasını gerektirir; bu yüzden balusteri yok. Tipinin baluster aralığını açın ya da korkuluğu kısaltın.
ab-model-datum-degenerate = "{ $name }" datumunun kullanılabilir bir çizgisi ya da düzlemi yok: akslar ve referans düzlemleri en az bir milimetre uzunlukta olmalı, çalışma düzlemi için datumu ya da aynı doğru üzerinde olmayan üç nokta gerekir.
ab-model-datum-label-duplicate = "{ $name }" etiketini binadaki { $count } aks kullanıyor. Birini yeniden adlandırın.
ab-model-location-setback = "{ $name }" parselinde { $count } duvar çekme mesafesini aşıyor.
ab-model-curtain-rule = Bir giydirme cephe tipinin ızgara kuralı çizgi yerleştiremiyor: değer pozitif bir sayı olmalı, sabit sayı en çok 150 olabilir, açı her yönde en çok 60 derece olmalı ve iki yön neredeyse paralel kalmamalı.
ab-model-curtain-panel = Giydirme cephe tipinin sistem paneli camlı, dolu ya da boştur. Kapı veya pencereyi gözün paneli olarak o göze verin.
ab-model-curtain-mullion = Bir giydirme cephe tipinde boyutu kullanılamaz bir doğrama ya da panel var: genişlik ve derinlik pozitif ve sınırlar içinde olmalı.
ab-model-curtain-limit = "{ $name }" giydirme cephesi, bir duvarın taşıyabileceğinden fazla ızgara düzenlemesi ya da panel seçimi tutuyor.
ab-model-curtain-insert = "{ $name }" giydirme cephesi bir kapı, pencere ya da boşluk barındırıyor. Bunun yerine duvarın bir gözüne kapı veya pencere paneli verin.
ab-model-curtain-cell-shape = "{ $name }" giydirme cephesinde kaldırılan ızgara parçaları dikdörtgen olmayan bir göz bırakıyor. İki göz arasındaki parçanın tamamını kaldırın.
ab-model-curtain-not-curtain = "{ $name }" bir giydirme cephe değil.
ab-model-curtain-unknown = "{ $name }" bu giydirme cephenin bir ızgara çizgisi, gözü ya da tipi değil.
ab-model-elevator-invalid = "{ $name }" asansörünün bir ölçüsü aralığın dışında ya da kapısı kuyusundan geniş.
ab-model-dormer-invalid = "{ $name }" çatı penceresinin bir ölçüsü aralığın dışında ya da duvarları çatı üzerinde duramıyor: genişliği, derinliği ve duvar yüksekliğini kontrol edin.
ab-model-skylight-invalid = "{ $name }" ışıklığı çatının tek bir düzlemi üzerinde durmalı: mahyadan, eğik mahyalardan ve saçaklardan uzaklaştırın ya da küçültün.
ab-model-roof-edge-profile = "{ $name }" çatı kenarı elemanı için en az bir eğimli çatı kenarı ve en az üç noktalı, kendini kesmeyen bir profil gerekir.
ab-model-roof-edge-orphan = "{ $name }" çatı kenarı elemanı, çatısında artık bulunmayan ya da eğimi olmayan { $count } kenarı adlandırıyor. Kenarları yeniden seçin ya da elemanı silin.
ab-model-stair-headroom = "{ $name }" merdiveninin ({ $x }, { $y }) m noktasındaki serbest yüksekliği { $clear } m; gereken { $least } m'nin altında, yolda "{ $by }" var.
ab-model-project-info-invalid = Proje bilgisi "{ $field }" geçerli değil. Yayın tarihini YYYY-AA-GG biçiminde, yapım yılını dört haneli yazın.
ab-model-param-identifier-invalid = "{ $identifier }" formüllerde bir değeri adlandıramaz: bir harf ya da "_" ile başlayan ASCII harfleri, rakamlar ve "_" kullanın; bir fonksiyon, birim, "true" ya da "false" olmasın.
ab-model-param-identifier-taken = "{ $identifier }" formül tanımlayıcısını başka bir parametre ya da değişken kullanıyor.
ab-model-param-value-invalid = "{ $parameter }" değeri veri tipine uymuyor.
ab-model-param-cycle = Bu formüller birbirini döngü içinde okuyor: { $cycle }. Birini değiştirin.
ab-model-param-rule = "{ $object }" üzerindeki "{ $parameter }" değeri kuralını bozuyor ({ $rule }).
ab-model-param-too-many = Bir belgede en çok { $limit } değişken ve { $limit } proje parametresi olabilir.
ab-model-param-category = "{ $parameter }" bu nesneye ya da kategoriye uygulanmaz.
ab-family-invalid = Aile tanımı geçersiz ({ $part }: { $reason }).
ab-family-limit-exceeded = Aile bir sınırı aşıyor ({ $limit }).
ab-family-text-invalid = Aile metni { $line }. satırda bozuk ({ $reason }).
ab-family-form-failed = { $form ->
        [none] Bu biçim
       *[other] "{ $form }" biçimi
    } oluşturulamıyor ({ $reason ->
        [outline] bir ana hat kapanmıyor, kendini kesiyor ya da boş
        [open] bir ana hat kapalı değil
        [path] yol yok, kendi üzerine dönüyor ya da kesitinin izin verdiğinden keskin dönüyor
        [crosses] biçim kendini keserdi
        [section] kesit kapalı bir ana hat değil
        [axis] etrafında döndürüldüğü çizgi ana hattın içinden geçiyor ya da yönü yok
        [no_material] geriye bir şey kalmıyor
        [taper] uç çok küçük ya da çok büyük
        [twist] burulma çok fazla
        [rise] kapalı bir yol yükselemez
        [value] bir sayı aralığının dışında
        [count] kopya sayısı çok fazla
        [too_large] çok fazla yüzeyi var
        [face] o yerde düz bir yüzey yok
        [plane] çalışma düzlemi burada kenarından görülüyor
        [joined] iki ya da daha çok dolu biçim seçin
        [spares] bir boşluk seçin ve dolu bir biçime tıklayın
        [part] buna sahip tek bir biçim seçin
        [frame] noktalar bir hareket belirtmiyor
       *[other] { $reason }
    }).
ab-family-plane-invalid = "{ $plane }" referans düzlemi bir konuma çözülemiyor.
ab-family-type-unknown = Ailede "{ $type }" adlı bir tip yok.
ab-family-test-failed = "{ $test }" sınama durumu başarısız oldu ({ $reason }).
ab-family-functions-newer = Aile, bu ürün sürümünde bulunandan daha yeni olan { $version } işlev kümesini gerektiriyor.
ab-family-checksum-mismatch = "{ $family }" ailesinin sağlama toplamı metniyle uyuşmuyor.
ab-family-dependency-missing = Paket, kullanılabilir olmayan "{ $name }" paketini gerektiriyor.
ab-family-package-invalid = Aile paketi bozuk ya da eksik ({ $reason }).
ab-family-family-conflict = "{ $family }" ailesi bu sürümde başka bir sağlama toplamıyla zaten yüklü.
ab-family-mapping-required = Güncelleme parametreleri kaldırıyor ya da türlerini değiştiriyor ({ $parameters }); sürdürmek için eşleyin.
ab-family-version-invalid = { $version } sürümü burada kullanılamaz ({ $reason }).
ab-family-evaluation-failed = "{ $instance }" aile örneği değerlendirilemiyor ({ $reason }).
ab-model-group-definition-missing = Grup örneğinin bir grup tanımı yok.
ab-model-group-levels-unmapped = Grubun her seviyesi aynı binanın bir katına eşlenmelidir.
ab-model-group-member-unknown = Grup örneği, grubun sahip olmadığı bir öğeyi dışarıda bırakıyor.
ab-model-group-member-direct = "{ $name }" grup tanımının bir öğesi doğrudan değiştirilemez. Grubun bir örneğini düzenleyip "Grubu düzenle" komutunu kullanın ya da örneği ayırın.
ab-health-reference-dangling = "{ $name }" nesnesinin "{ $field }" başvurusu, bu belgede bulunmayan { $target } nesnesini gösteriyor. Belgeyi onarmak için başvuruyu temizleyin.
ab-health-type-unknown = "{ $name }" nesnesi, bu uygulamanın bilmediği "{ $type }" tipinde. İçeriği okunmadan korunuyor.
ab-health-schema-unknown = "{ $name }" nesnesi, "{ $type }" tipinin bu uygulamanın bilmediği { $version } sürümüyle yazılmış. İçeriği okunmadan korunuyor.
ab-health-schema-ahead = "{ $name }" nesnesi, "{ $type }" tipinin daha yeni bir sürümüyle (sürüm { $version }) yazılmış. Bu uygulama bildiği alanları okur, gerisini korur.
ab-model-annotation-orphaned = "{ $view }" görünümündeki { $kind }, bağlı olduğu öğe silindiği için yetim kaldı. Yeniden bağlayın veya silin.
ab-model-sheet-item-invalid = Pafta öğesi gösterdiği şeye ihtiyaç duyar: çizelge öğesi bir çizelgeye, ölçek çubuğu aynı paftadaki bir görünüm penceresine.
ab-model-viewport-view-kind = Görünüm penceresi bir plan görünümünü, kesiti, cepheyi ya da 3B görünümü gösterir.
ab-model-view-on-two-sheets = Bu görünüm zaten bir paftaya yerleştirildi. Bir görünüm yalnızca tek bir görünüm penceresinde yer alır.
ab-model-schedule-field-unknown = Çizelgede "{ $field }" alanı yok. Kategorisine ait bir alan seçin veya hesaplanan alana harf, rakam ve alt çizgiden oluşan yeni bir anahtar verin.
ab-model-schedule-field-duplicate = Çizelge "{ $field }" alanını iki kez gösteriyor.
ab-model-schedule-formula-invalid = Hesaplanan "{ $field }" alanı bir sayı, bir metin veya bir doğruluk değeri vermelidir.
ab-model-schedule-too-large = Çizelgede bir çizelgenin taşıyabileceğinden çok alan veya sıralama anahtarı var.
ab-model-structure-invalid = "{ $name }" öğesinin bir ölçüsü aralık dışında, kesiti yok ya da üstü tabanından yüksek değil.
ab-model-run-invalid = Hat geçerli değil: en az iki ayrı nokta, sınırlar içinde ölçüler ve hattın taşıdığını taşıyan bir sistem gerekir.
ab-model-separation-short = Mahal ayırıcı çizgi en az 5 cm uzunluğunda olmalıdır.
ab-model-terrain-invalid = Arazi noktaları bir yüzey oluşturmuyor: bir doğru üzerinde olmayan en az üç nokta gerekir.
ab-model-boundary-invalid = Sınır kendisiyle kesişiyor veya bir alan kapatmıyor.
ab-model-piles-outside-cap = "{ $name }" kazıkları başlığın dışına taşıyor. Başlığı büyütün ya da daha az veya daha sık kazık kullanın.
ab-model-element-overlap = "{ $name }" ve "{ $other }" üst üste duruyor. Birini silin.
ab-model-column-exists = Bu noktada zaten "{ $name }" var.
ab-model-graph-unreadable = Metin, bu sürümün okuduğu bir düğüm grafiği değil.
ab-model-graph-loop = Bu düğümler birbirinin sonucuna ihtiyaç duyardı.
ab-model-graph-input = “{ $name }” girişine başka bir değer gerekiyor.
ab-model-graph-waits = Önündeki düğümü bekliyor.
ab-model-graph-too-many = Grafik çok fazla değer üretiyor; en çok { $max }.
ab-model-graph-kind = Bu sürümde bu düğüm türü yok.
ab-model-dimension-not-kept = "{ $view }" görünümündeki kilitli ya da eşit aralıklı bir ölçü artık tutmuyor. Seçip özelliklerde Düzelt deyin.
