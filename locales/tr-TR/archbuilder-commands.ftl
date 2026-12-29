# archbuilder-commands iletileri: hata kodları ve komut etiketleri. Tanımlayıcılar locales/en-US/archbuilder-commands.ftl ile aynıdır.

ab-cmd-export-over-project = “{ $file }” bir ArchBuilder projesi. Dışa aktarma bir projenin üzerine yazmaz; başka bir dosya adı seçin.
ab-cmd-document-not-empty = Zaten projesi olan bir belgede yeni proje oluşturulamaz.
ab-cmd-kind-mismatch = Bu komut, bu türdeki bir nesne üzerinde çalışmaz.
ab-cmd-no-building = Belgede kat eklenecek bir bina yok.
ab-cmd-set-no-body = "{ $set }" kümesinde çizilebilecek bir şey yok. Duvar, kiriş veya başka parçalar ekleyin.
ab-cmd-no-runs = Çizilecek kanal, boru veya kablo tavası yok. Önce bir tane çizin ya da birkaçını seçin.
ab-cmd-nothing-to-number = Burada numaralanacak bu türden bir öğe yok.
ab-cmd-element-renumber-label = Numarala
ab-cmd-element-renumber-description = Mahalleri, kapıları, kolonları ve öteki öğeleri plandaki yerlerine göre ya da bir çizgi boyunca, bir kalıba göre numaralar.
ab-cmd-project-set-targets-label = İmar sınırları ve ihtiyaç programı
ab-cmd-project-set-targets-description = Parsel alanını, TAKS, emsal ve kat sınırlarını, neyin emsale girdiğini ve ihtiyaç programını belirler.
ab-cmd-model-ratios-label = TAKS ve emsal
ab-cmd-model-ratios-description = Taban alanını ve emsale giren alanı parsele oranlar; kat ve birim alanlarını verir.
ab-cmd-model-program-label = İhtiyaç programı denetimi
ab-cmd-model-program-description = Modeldeki mahalleri ihtiyaç programıyla karşılaştırır: sayı, büyüklük ve yanında olması gereken mahal.
ab-cmd-run-draw-parts-label = İmalat çizimleri
ab-cmd-run-draw-parts-description = Seçili kanal, boru ve tavaları, seçim yoksa hepsini atölye için çizer: parçaları, poz numaraları ve parça listesiyle bir pafta, kanalların açınım paftaları, boru ve tavaların kesim listesi.
ab-cmd-set-draw-label = Montaj çiz
ab-cmd-set-draw-description = Seçili öğelerin veya bir seçim kümesinin planını, görünüşünü, kesitini, 3D görünümünü ve parça listesini kendi paftasında yapar.
ab-cmd-accessory-no-room = "{ $run }" hattının bu düz parçası bu aksesuar için çok kısa. Daha uzun bir parçaya yerleştirin.
ab-cmd-delete-unfits = "{ $deleted }" silinemez: "{ $name }", ucu onsuz değişen "{ $wall }" duvarına artık sığmaz (boşluk o zaman duvar boyunca { $from } m ile { $to } m arasında olmalıdır). Önce "{ $name }" öğesini taşıyın ya da silin.
ab-cmd-nothing-selected = Önce nesneleri seçin.
ab-cmd-field-unknown = "{ $field }" alanı değiştirilemez.
ab-cmd-value-invalid = Değer bu alana uygun değil.
ab-cmd-last-storey = Binanın son katı silinemez. Bir binada en az bir kat bulunur.
ab-cmd-storey-elevation-taken = "{ $name }" katı zaten bu kotta. Bu kata başka bir kot verin.
ab-cmd-element-identical = "{ $name }" aynı sınır, tip ve yükseklikle zaten orada. Yeni bir eleman eklenmedi.

ab-cmd-project-new-label = Yeni proje
ab-cmd-project-new-description = Bir arsa, bir bina ve seviyeleriyle birlikte üç kat içeren proje oluşturur.
ab-cmd-storey-add-label = Kat ekle
ab-cmd-storey-add-description = Binaya bir kat ve seviyesi ekler; kot verilmezse en yüksek seviyenin üzerine koyar.
ab-cmd-storey-rename-label = Katı yeniden adlandır
ab-cmd-storey-rename-description = Bir katı ve seviyesini yeniden adlandırır.
ab-cmd-storey-delete-label = Katı sil
ab-cmd-storey-delete-description = Bir katı ve seviyesini siler. Binanın son katı silinemez.
ab-cmd-building-add-label = Bina ekle
ab-cmd-building-add-description = Araziye, taban kotunda tek katlı yeni bir bina ekler.
ab-cmd-building-rename-label = Binayı yeniden adlandır
ab-cmd-building-rename-description = Bir binayı yeniden adlandırır.
ab-cmd-level-set-elevation-label = Kotu değiştir
ab-cmd-level-set-elevation-description = Bir seviyenin ya da bir katın seviyesinin kotunu değiştirir.
ab-cmd-object-rename-label = Yeniden adlandır
ab-cmd-object-rename-description = Bir projeyi, arsayı, binayı, katı ya da seviyeyi yeniden adlandırır.
ab-cmd-object-select-label = Seç
ab-cmd-object-select-description = Nesneleri seçer; bir seviye çizgisi, katını seçer.
ab-cmd-property-set-label = Özelliği değiştir
ab-cmd-property-set-description = Mekânsal yapıdaki nesnelerin bir alanını değiştirir; Özellikler panelinin komutudur.

ab-cmd-storey-has-stair = Kat silinemez, çünkü "{ $name }" merdiveni bu kata çıkıyor. Önce merdiveni silin ya da üst seviyesini değiştirin.
ab-cmd-storey-has-walls = Kat silinemez, çünkü üzerinde duvar ya da döşeme var (adet: { $count }). Önce onları silin.
ab-cmd-wall-end-same = Bitiş noktası başlangıç noktasıyla aynı. Duvarın bir uzunluğu olmalı.
ab-cmd-wall-create-label = Duvar
ab-cmd-wall-create-description = Bir kata, iki noktalı bir eksen çizgisinden; kalınlık, kat seviyesinden başlayan yükseklik ve konum çizgisiyle duvar yerleştirir.
ab-cmd-wall-create-arc-label = Yay Duvar Çiz
ab-cmd-wall-create-arc-description = Duvarları yay olarak çizer: başlangıç noktası, bitiş noktası ve yay üzerinde bir nokta. Yay anahtar sözcüğü düz duvara geçirir.
ab-cmd-wall-delete-label = Duvarı Sil
ab-cmd-wall-delete-description = Duvarları siler; duvar belirtilmezse seçili olanları.
ab-cmd-wall-flip-label = Duvarı Çevir
ab-cmd-wall-flip-description = Duvarları çevirir: eksen çizgisi ters çevrilir, dış taraf yer değiştirir; konum çizgisi aynı kalır.
ab-cmd-wall-set-arc-label = Yay Duvar
ab-cmd-wall-set-arc-description = Duvarları bir bombe değeriyle ya da yay üzerindeki bir noktayla yay yapar veya yeniden düzleştirir; eğri bir duvarın yarıçapını, açısını ya da yay uzunluğunu ayarlar: yarıçap iki ucu da korur, açı ve yay uzunluğu merkezi ve bir ucu korur. Kapı ve pencereler duvar boyunca yerlerini korur.
ab-cmd-wall-set-lean-label = Eğim ve Daralma
ab-cmd-wall-set-lean-description = Duvar yüzlerini düşeyden eğer: eğimli duvar için bir açı, daralan duvar için iki açı.
ab-cmd-wall-set-profile-label = Duvar Profilini Düzenle
ab-cmd-wall-set-profile-description = Duvar kesitinin dikdörtgenini çizilmiş bir profille (içinde boşluklarla) değiştirir veya dikdörtgeni geri getirir.
ab-cmd-wall-set-bands-label = Duvar Bantları
ab-cmd-wall-set-bands-description = Duvar yüzlerindeki çıkıntılı veya girintili yatay ve düşey bantları belirler.
ab-cmd-wall-add-band-label = Duvar Silmesi
ab-cmd-wall-add-band-description = Duvarların bir yüzü boyunca subasman, saçak silmesi, kat silmesi ya da oyuk ekler veya o yüzdekileri kaldırır.
ab-prompt-wall-band-kind = Duvar silmesi: seçili duvarlar boyunca ne eklensin?
ab-prompt-wall-band-face = Hangi yüze?
ab-prompt-wall-band-position = Alt kenarının duvar tabanından yüksekliği
ab-prompt-wall-band-height = Yüksekliği
ab-prompt-wall-band-depth = Yüzden derinliği
ab-keyword-wall-band-plinth = Subasman
ab-keyword-wall-band-cornice = Saçak silmesi
ab-keyword-wall-band-course = Kat silmesi
ab-keyword-wall-band-groove = Oyuk
ab-keyword-wall-band-remove = Kaldır
ab-keyword-wall-band-exterior = Dış
ab-keyword-wall-band-interior = İç
ab-cmd-wall-stack-type-label = Katmanlı Duvar Tipi
ab-cmd-wall-stack-type-description = Tabandan yukarı sabit yüksekliklerde ve tek değişken bölümle üst üste konan temel duvar tiplerinden bir duvar tipi oluşturur. Başka duvar tipleri gibi duvarlara atanır.
ab-cmd-wall-move-end-label = Duvar Ucunu Taşı
ab-cmd-wall-move-end-description = Bir duvarın bir ucunu bir noktaya taşır; öbür uç yerinde kalır, kapı ve pencereler duvar boyunca yerlerini korur, korumazsa taşıma onları adlandırarak reddedilir. Köşe birlikte taşınmadıkça o uca değen duvarlar yerinde kalır ve köşe açılır.
ab-cmd-wall-set-length-label = Duvar Uzunluğunu Ayarla
ab-cmd-wall-set-length-description = Bir duvarın uzunluğunu ayarlar: bir uç yerinde kalır, öbürü duvarın doğrusu boyunca, eğri duvarda çemberi boyunca gider. Yalnızca bu duvar değişir.
ab-cmd-object-delete-label = Sil
ab-cmd-object-delete-description = Seçili duvarları siler; duvar seçili değilse seçili katı siler.

ab-prompt-wall-start = { $storey } üzerinde duvar: başlangıç noktasını belirtin (kalınlık { $thickness }, { $bound ->
        [level] üst kot { $top }
       *[free] yükseklik { $height }
    }, çizgi { $location ->
        [exterior] dış yüz
        [interior] iç yüz
        [core_center] çekirdek ekseni
        [core_exterior] çekirdek dış yüzü
        [core_interior] çekirdek iç yüzü
       *[other] eksen
    }{ $join ->
        [false] , köşeler ayrık
       *[other] { "" }
    }{ $flip ->
        [true] , çevrilmiş
       *[other] { "" }
    })
ab-prompt-wall-end = { $storey } üzerinde duvar: sonraki noktayı belirtin ya da bitirmek için Enter'a basın (kalınlık { $thickness }, { $bound ->
        [level] üst kot { $top }
       *[free] yükseklik { $height }
    }, çizgi { $location ->
        [exterior] dış yüz
        [interior] iç yüz
        [core_center] çekirdek ekseni
        [core_exterior] çekirdek dış yüzü
        [core_interior] çekirdek iç yüzü
       *[other] eksen
    }{ $join ->
        [false] , köşeler ayrık
       *[other] { "" }
    }{ $flip ->
        [true] , çevrilmiş
       *[other] { "" }
    })
ab-prompt-wall-thickness = Duvar kalınlığı (şimdi { $thickness })
ab-prompt-wall-height = Duvar yüksekliği (şimdi { $height })
ab-prompt-wall-location = Konum çizgisi
ab-keyword-wall-thickness = Kalınlık
ab-keyword-wall-height = Yükseklik
ab-keyword-wall-location = Konum çizgisi
ab-keyword-wall-flip = Çevir
ab-keyword-wall-arc = Yay
ab-prompt-wall-through = Yay üzerinde bir nokta seçin
ab-keyword-wall-top = Üst kot
ab-keyword-wall-done = Bitir
ab-keyword-wall-close = Kapat
ab-keyword-wall-center = Eksen
ab-keyword-wall-exterior = Dış yüz
ab-keyword-wall-interior = İç yüz
ab-cmd-wall-join-style-label = Duvar Birleşim Biçimi
ab-cmd-wall-join-style-description = Duvarların bir ya da iki ucunun karşılaştığı duvarlarla nasıl birleşeceğini belirler: otomatik, alın, kare ya da birleşmesiz.
ab-cmd-wall-disallow-join-label = Duvar Birleşimini Engelle
ab-cmd-wall-disallow-join-description = Duvar uçlarını kare bırakır ve her birleşimin dışında tutar; duvarlar orada çakışabilir.
ab-cmd-wall-allow-join-label = Duvar Birleşimine İzin Ver
ab-cmd-wall-allow-join-description = Duvar uçlarını otomatik birleşimlere geri alır.
ab-cmd-no-wall-selected = Önce bir duvarı gösterin ya da seçin.
ab-cmd-no-insert-selected = Önce bir kapı ya da pencere seçin.
ab-cmd-door-place-label = Kapı
ab-cmd-door-place-description = Bir duvara, boyunca bir mesafede; genişlik, yükseklik, kanat yönü ve açılış yönüyle kapı yerleştirir.
ab-cmd-window-place-label = Pencere
ab-cmd-window-place-description = Bir duvara, boyunca bir mesafede; genişlik, yükseklik, denizlik yüksekliği, kanat yönü ve açılış yönüyle pencere yerleştirir.
ab-cmd-insert-flip-hand-label = Kanat Yönünü Çevir
ab-cmd-insert-flip-hand-description = Kapı ve pencerelerin kanat yönünü çevirir: menteşe karşı tarafa geçer.
ab-cmd-insert-flip-facing-label = Açılış Yönünü Çevir
ab-cmd-insert-flip-facing-description = Kapı ve pencerelerin açılış yönünü çevirir: kanat duvarın öbür yanına açılır.
ab-prompt-door-place = Kapı ({ $wall }): duvara tıklayın ya da mesafe yazın ({ $width } x { $height })
ab-prompt-window-place = Pencere ({ $wall }): duvara tıklayın ya da mesafe yazın ({ $width } x { $height })
ab-prompt-insert-width = Genişlik (şimdi { $width })
ab-prompt-insert-height = Yükseklik (şimdi { $height })
ab-prompt-insert-sill = Denizlik yüksekliği (şimdi { $sill })
ab-keyword-insert-width = Genişlik
ab-keyword-insert-height = Yükseklik
ab-keyword-insert-sill = Denizlik yüksekliği
ab-keyword-insert-hand = Kanat yönü
ab-keyword-insert-facing = Açılış yönü
ab-cmd-floor-arcs-unsupported = { $name } döşemesinin yay kenarları var ve bu komut onları koruyamaz. Kenarları düz yapın ya da sınırını düzenleyin.
ab-cmd-floor-no-loop = Bu duvarlar kapalı bir sınır oluşturmuyor. Alanı çevreleyen, uç uca gelen duvarları seçin ya da kapalı bir duvar halkasının içine tıklayın.
ab-cmd-floor-walls-parallel = Sınırda birbirini izleyen iki duvar paralel, kesişmiyorlar. Köşelerde buluşan duvarları seçin.
ab-cmd-no-floor-selected = Adı verilmiş ya da seçili bir döşeme yok. Önce bir döşeme seçin.
ab-cmd-floor-too-big = Bir döşeme en çok { $loops } halka ve toplam { $points } nokta alabilir.
ab-cmd-floor-create-label = Döşeme
ab-cmd-floor-create-description = Bir katta; seçilen duvarlardan (kenarlar duvar yüzlerini izler) ya da çizilen bir sınırdan; kalınlığı ve üst yüzünün kat seviyesine göre kot farkıyla döşeme oluşturur.
ab-cmd-floor-edit-boundary-label = Sınırı düzenle
ab-cmd-floor-edit-boundary-description = Döşemenin dış sınırını ve boşluklarını, yaylar ve kenarların izlediği duvarlarla birlikte tek adımda değiştirir.
ab-cmd-floor-add-hole-label = Döşeme boşluğu
ab-cmd-floor-add-hole-description = Çizilen kapalı bir sınırdan döşemede boşluk açar.
ab-prompt-floor-pick = { $storey } üzerinde döşeme: bir duvara ya da kapalı bir duvar halkasının içine tıklayın ({ $face ->
        [exterior] dış yüz
       *[interior] iç yüz
    }, kalınlık { $thickness }, kot farkı { $offset }). { $count } duvar seçildi; bitirmek için Enter'a basın.
ab-prompt-floor-start = { $storey } üzerinde döşeme: sınırın ilk noktasını belirtin (kalınlık { $thickness }, kot farkı { $offset }).
ab-prompt-floor-next = { $storey } üzerinde döşeme: sonraki noktayı belirtin ya da bitirmek için Enter'a basın veya Kapat'ı seçin ({ $count } nokta, kalınlık { $thickness }, kot farkı { $offset }).
ab-prompt-floor-hole-start = { $floor } içinde boşluk: boşluğun ilk noktasını belirtin.
ab-prompt-floor-hole-next = { $floor } içinde boşluk: sonraki noktayı belirtin ya da bitirmek için Enter'a basın veya Kapat'ı seçin ({ $count } nokta).
ab-prompt-floor-thickness = Döşeme kalınlığı (şimdi { $thickness })
ab-prompt-floor-offset = Kat seviyesine göre üst kot farkı (şimdi { $offset })
ab-keyword-floor-thickness = Kalınlık
ab-keyword-floor-offset = Kot farkı
ab-keyword-floor-interior = İç yüz
ab-keyword-floor-exterior = Dış yüz
ab-keyword-floor-sketch = Çiz
ab-keyword-floor-walls = Duvar seç
ab-keyword-floor-done = Bitir
ab-keyword-floor-close = Kapat
ab-keyword-floor-undo = Noktayı geri al

ab-cmd-not-movable = Katlar ve seviyeler taşınamaz, kopyalanamaz, döndürülemez ya da aynalanamaz.
ab-cmd-insert-alone = Tek başına bir kapı ya da pencere yalnızca duvarı boyunca kayabilir. Duvarını onunla birlikte döndürün ya da aynalayın.
ab-cmd-mirror-axis = Ayna çizgisinin iki noktası farklı olmalıdır.
ab-cmd-foreign-mirror = İçe aktarılmış öğeler aynalanamaz: şekilleri kendi yönelimini korur. Hiçbir şey değiştirilmedi.
ab-cmd-foreign-shape = İçe aktarılmış bir öğenin şekli taşınamadı ya da kopyalanamadı. Hiçbir şey değiştirilmedi.
ab-cmd-modify-move-label = Taşı
ab-cmd-modify-move-description = Seçilen duvarları, döşemeleri, kapıları ve pencereleri taşır; kapı ve pencereler duvarını izler, tek başına biri duvarı boyunca kayar.
ab-cmd-modify-copy-label = Kopyala
ab-cmd-modify-copy-description = Seçilen duvarları (kapı ve pencereleriyle) ve döşemeleri bir yer değiştirmeyle kopyalar; kopyalar yeni adlar alır.
ab-cmd-modify-rotate-label = Döndür
ab-cmd-modify-rotate-description = Seçilen nesneleri bir taban noktası çevresinde bir açıyla ya da bir başvuru açısından yeni açıya döndürür.
ab-cmd-modify-mirror-label = Aynala
ab-cmd-modify-mirror-description = Seçilen nesneleri bir çizgiye göre aynalar, özgünleri tutar ya da siler; aynalanan kapı ve pencerelerin yönü değişir.
ab-prompt-modify-base = Taban noktasını belirtin veya [Yer değiştirme]:
ab-prompt-modify-second-move = İkinci noktayı belirtin veya bir uzunluk yazın:
ab-prompt-modify-second-copy = İkinci noktayı belirtin (bitirmek için Enter):
ab-prompt-modify-displacement = Yer değiştirmeyi belirtin (örneğin 12,0):
ab-prompt-rotate-base = Taban noktasını belirtin:
ab-prompt-rotate-angle = Dönme açısını belirtin veya [Başvuru]:
ab-prompt-rotate-reference = Başvuru açısını belirtin:
ab-prompt-rotate-new = Yeni açıyı belirtin:
ab-prompt-mirror-first = Ayna çizgisinin ilk noktasını belirtin:
ab-prompt-mirror-second = Ayna çizgisinin ikinci noktasını belirtin:
ab-prompt-mirror-erase = Özgün nesneler silinsin mi? [Evet/Hayır] <Hayır>:
ab-keyword-modify-displacement = Yer değiştirme
ab-keyword-rotate-reference = Başvuru
ab-keyword-yes = Evet
ab-keyword-no = Hayır
ab-prompt-modify-select = Nesneleri seçin (her tıklama ekler, Ctrl+tıklama çıkarır; soldan sağa pencere, sağdan sola kesen pencere), sonra Enter'a basın:
ab-cmd-select-before-points = Nokta vermeden önce nesneleri seçin (tıklayın ya da pencere sürükleyin) ve Enter'a basın.

ab-cmd-room-no-region = Bu nokta kapalı bir duvar halkasının içinde değil. Bir alanı çevreleyen duvarların içine tıklayın.
ab-cmd-room-region-taken = Bu bölgede zaten bir mahal var.
ab-cmd-room-none-missing = Bu katta kapalı her bölgede zaten bir mahal var.
ab-cmd-room-region-unresolved = Duvarlarla çevrili { $count } bölgenin sınırı çözülemedi, bu yüzden mahalleri yok. Çevrelerindeki duvarları kontrol edin.
ab-cmd-room-region-sliver = Bu bölge { $area } m², en küçük mahal alanı olan { $least } m² değerinden küçük: duvarlar arasında kalan dar bir şerit, mahal almaz.
ab-cmd-room-only-slivers = Mahalli olmayan her bölge en küçük mahal alanı olan { $least } m² değerinden küçük ({ $count } dar şerit): mahal yerleştirilmedi.
ab-cmd-room-label-far = "{ $name }" mahalinin etiketi mahalden katın genişliğinden daha uzağa düşüyor. Daha yakına koyun.
ab-cmd-room-move-label-label = Mahal Etiketini Taşı
ab-cmd-room-move-label-description = Bir mahalin etiketini mahalin içindeki ya da yanındaki bir noktaya (yanındaysa mahale bir kılavuz çizgisiyle) ya da yeniden otomatik yerine koyar. Mahalin kendisi, sınırı ve alanı değişmez.
ab-cmd-room-place-label = Mahal
ab-cmd-room-place-description = Bir katta, duvarlarla kapanan bir bölgenin içindeki noktaya mahal yerleştirir. Sınır, alan, çevre ve hacim duvarları izler; mahal katın sıradaki numarasını alır.
ab-cmd-room-place-all-label = Tüm mahalleri yerleştir
ab-cmd-room-place-all-description = Bir katta, mahalli olmayan kapalı her bölgeye mahal yerleştirir.
ab-prompt-room-place = { $storey } üzerinde mahal: duvarlarla kapanan bir bölgenin içine tıklayın, bitirmek için Esc.
ab-cmd-clipboard-paste-label = Yapıştır
ab-cmd-clipboard-paste-description = Panodaki nesnelerin (kapı ve pencereli duvarlar, döşemeler ve mahaller) kopyalarını bir ekleme noktasına ya da yerine yapıştırır.
ab-cmd-clipboard-paste-storey-label = Kata Yapıştır
ab-cmd-clipboard-paste-storey-description = Panodaki nesnelerin kopyalarını aynı plan konumunda başka bir kata yapıştırır; kotlar kata göre değişir.
ab-prompt-paste-point = Ekleme noktasını belirtin (yerine yapıştırmak için Enter):
ab-cmd-clipboard-empty = Henüz hiçbir şey kopyalanmadı. Önce duvar, döşeme, kapı, pencere ya da mahal seçip kopyalayın.
ab-cmd-storey-not-selected = Önce hedef katı seçin (örneğin yapı ağacından), sonra kata yapıştırın.
ab-cmd-shortcuts-invalid = Dosya bir kısayol tablosu değil ya da iki harf olmayan bir tuşa ya da var olmayan bir komuta bağlanmış.
ab-cmd-object-not-found = { $id } tanıtıcılı bir nesne yok.
ab-cmd-stair-create-label = Merdiven
ab-cmd-stair-create-description = Bir katın seviyesinden üstteki seviyeye merdiven oluşturur: düz, sahanlıklı ya da kama basamaklı L veya U dönüşlü ya da sarmal; genişlik, basamak derinliği ve en yüksek rıht verilir; rıht sayısı ve yüksekliği seviyelerden çıkar.
ab-prompt-stair-start = { $storey } üzerinde merdiven ({ $shape ->
    [l_turn] { $turn ->
        [right] sağa
       *[left] sola
    } L dönüş
    [l_winder] { $turn ->
        [right] sağa
       *[left] sola
    } kama basamaklı L dönüş
    [u_winder] { $turn ->
        [right] sağa
       *[left] sola
    } kama basamaklı U dönüş
    [spiral] { $turn ->
        [right] sağa
       *[left] sola
    } sarmal
    [u_turn] { $turn ->
        [right] sağa
       *[left] sola
    } U dönüş
   *[straight] düz
}, { $risers } rıht × { $riser }, genişlik { $width }, basamak { $tread }): başlangıcı, yani ilk rıhtın ortasını belirtin ya da bir seçenek seçin.
ab-prompt-stair-direction = Merdiven ({ $risers } rıht × { $riser }, genişlik { $width }, basamak { $tread }): ilk kolun yönünü belirtin ya da bir seçenek seçin.
ab-prompt-stair-turn = Çıkarken hangi yana dönsün?
ab-prompt-stair-width = Merdiven genişliği (şimdi { $width })
ab-prompt-stair-tread = Basamak derinliği (şimdi { $tread })
ab-keyword-stair-straight = Düz
ab-keyword-stair-l-turn = L dönüş
ab-keyword-stair-u-turn = U dönüş
ab-keyword-stair-l-winder = L dönüş (kama basamaklı)
ab-keyword-stair-u-winder = U dönüş (kama basamaklı)
ab-keyword-stair-spiral = Sarmal
ab-keyword-stair-radius = İç yarıçap
ab-prompt-stair-radius = İç kenarın yarıçapı (şimdi { $radius })
ab-keyword-stair-left = Sol
ab-keyword-stair-right = Sağ
ab-keyword-stair-width = Genişlik
ab-keyword-stair-tread = Basamak
ab-prompt-stair-turn-again = "{ $typed }" bir yan değil. Sol (s) ya da Sağ (a) yanıtını verin veya gösterilen yan için Enter'a basın.

ab-cmd-field-from-type = { $field } tipten gelir. Tipi düzenleyin ya da seçili nesneler için başka bir tip seçin.
ab-cmd-type-unknown = "{ $name }" adında bir tip yok. Bu türün tiplerinden birini seçin.
ab-cmd-type-in-use = "{ $name }" tipini { $count ->
        [one] bir nesne
       *[other] { $count } nesne
    } kullanıyor. Yerine geçecek bir tip seçin, sonra silin.
ab-cmd-type-last = "{ $name }" türünün son tipidir ve silinemez. Önce çoğaltın ya da düzenleyin.
ab-cmd-type-kind = Nesneler o tipin türünden değil. Duvar duvar tipi, döşeme döşeme tipi, kapı kapı tipi, pencere pencere tipi alır.
ab-cmd-type-set-label = Tipi Düzenle
ab-cmd-type-set-description = Bir tipin adını, katmanlarını, çekirdeğini, özelliklerini ya da boyutunu değiştirir; tipin bütün nesneleri tek adımda onunla birlikte değişir.
ab-cmd-type-duplicate-label = Tipi Çoğalt
ab-cmd-type-duplicate-description = Bir tipin yeni adla kopyasını oluşturur.
ab-cmd-type-delete-label = Tipi Sil
ab-cmd-type-delete-description = Bir tipi siler; onu kullanan nesneler yerine geçen tipi alır.
ab-cmd-type-assign-label = Tipi Değiştir
ab-cmd-type-assign-description = Seçili duvar, döşeme, kapı ya da pencerelere kendi türlerinden başka bir tip verir.
ab-cmd-type-match-label = Tipi Eşle
ab-cmd-type-match-description = Seçili nesnelere aynı türden bir kaynak nesnenin tipini verir.
ab-cmd-type-upgrade-label = Tip Ekle
ab-cmd-type-upgrade-description = Tipi olmayan her duvar, döşeme, kapı ve pencereye boyutuna uyan bir tip verir; uyan yoksa oluşturur.

ab-type-wall-generic = Genel 200
ab-type-wall-cavity = Dış yığma boşluklu duvar
ab-type-wall-partition = İç bölme 100
ab-type-floor-generic = Genel 200
ab-type-floor-slab = Şap ve kaplamalı betonarme döşeme
ab-type-door-single = Tek kanat 900 × 2100
ab-type-door-double = Çift kanat 1500 × 2100
ab-type-window-large = Pencere 1200 × 1500
ab-type-window-small = Pencere 600 × 600
ab-type-wall-generated = Genel { $mm }
ab-type-floor-generated = Genel { $mm }
ab-type-roof-generic = Genel çatı 300
ab-type-roof-rafters = Yalıtımlı ahşap mertek ve kiremit
ab-type-roof-generated = Çatı { $mm }
ab-material-roof-tiles = Kiremit
ab-material-battens = Ahşap çıta
ab-material-roof-underlay = Çatı altı örtüsü
ab-material-rafters-insulation = Yalıtımlı ahşap mertek
ab-type-door-generated = Kapı { $width } × { $height }
ab-type-window-generated = Pencere { $width } × { $height }
ab-type-copy-name = { $name } ({ $n })
ab-material-generic = Genel
ab-material-brick = Tuğla
ab-material-air = Hava boşluğu
ab-material-insulation = Yalıtım
ab-material-vapor-barrier = Buhar kesici
ab-material-concrete-block = Beton blok
ab-material-plaster = Sıva
ab-material-gypsum-board = Alçı levha
ab-material-steel-stud = Çelik dikme
ab-material-floor-finish = Döşeme kaplaması
ab-material-screed = Şap
ab-material-separation-layer = Ayırma katmanı
ab-material-concrete = Beton
ab-keyword-wall-core-center = Çekirdek ekseni
ab-keyword-wall-core-exterior = Çekirdek dış yüzü
ab-keyword-wall-core-interior = Çekirdek iç yüzü
ab-type-door-sliding = Sürme 1800 × 2100
ab-type-window-sliding = Sürme pencere 1800 × 1200

## Hizala, ötele, kırp, böl, birleştir, dizi, sabitle

ab-cmd-modify-align-label = Hizala
ab-cmd-modify-align-description = Bir elemanı, seçilen çizgisi bir referans çizgisinin üzerine gelecek şekilde döndürür ve taşır: duvar yüzü veya eksen çizgisi ya da döşeme kenarı. Duvarlar birleşimlerini korur, kapı ve pencereleri onları izler.
ab-cmd-modify-offset-label = Ötele
ab-cmd-modify-offset-description = Seçilen duvarları ve döşeme sınırlarını seçilen noktanın tarafına doğru bir mesafe kadar taşır veya kopyalar. Uç uca birleşen duvarlar zincir olarak taşınır.
ab-cmd-modify-trim-label = Köşeye kırp
ab-cmd-modify-trim-description = İki duvarı temiz bir köşede buluşacak şekilde kırpar veya uzatır; her birinin seçilen kısmı kalır.
ab-cmd-modify-trim-to-label = Sınıra kırp
ab-cmd-modify-trim-to-description = Duvarları birer birer seçilen sınır çizgisine kırpar veya uzatır; seçilen kısım kalır.
ab-cmd-modify-trim-many-label = Birden çoğunu sınıra kırp
ab-cmd-modify-trim-many-description = Birden çok duvarı aynı anda seçilen sınır çizgisine kırpar veya uzatır; Enter seçimi bitirir.
ab-cmd-wall-split-label = Duvarı böl
ab-cmd-wall-split-description = Bir duvarı bir noktada veya en yakın ucundan bir mesafede, isteğe bağlı bir boşlukla ikiye böler. Kapı ve pencereler onları taşıyan parçaya geçer.
ab-cmd-wall-merge-label = Duvarları birleştir
ab-cmd-wall-merge-description = Uç uca değen, aynı doğrultudaki, aynı tip ve yükseklikteki iki duvarı tek duvarda birleştirir; kapı ve pencereleri onlarla gider.
ab-cmd-modify-array-label = Doğrusal dizi
ab-cmd-modify-array-description = Seçimin bağımsız kopyalarını bir aralıkla veya son kopyaya olan mesafeyle sıra halinde yapar.
ab-cmd-modify-array-radial-label = Dairesel dizi
ab-cmd-modify-array-radial-description = Seçimin bağımsız kopyalarını bir merkez çevresinde, bir açı boyunca yapar.
ab-cmd-element-pin-label = Sabitle
ab-cmd-element-pin-description = Seçilen elemanları sabitler: onları taşıyacak, biçimini değiştirecek veya silecek komutlar reddedilir.
ab-cmd-element-unpin-label = Sabitlemeyi kaldır
ab-cmd-element-unpin-description = Seçilen elemanların sabitlemesini kaldırır.

ab-prompt-align-reference = Referans çizgisini seçin (duvar yüzü veya eksen çizgisi ya da döşeme kenarı):
ab-prompt-align-target = Ona hizalanacak çizgiyi seçin:
ab-prompt-offset-distance = Öteleme mesafesini yazın veya ötelenecek noktayı seçin ya da [Kopyala/Taşı]:
ab-prompt-offset-side = Ötelenecek tarafı seçin:
ab-keyword-offset-copy = Kopyala
ab-keyword-offset-move = Taşı
ab-prompt-trim-first = Birinci duvarı kalacak kısmından seçin:
ab-prompt-trim-other = İkinci duvarı kalacak kısmından seçin:
ab-prompt-trim-boundary = Sınır çizgisini seçin:
ab-prompt-trim-target = Kırpılacak veya uzatılacak duvarı kalacak kısmından seçin:
ab-prompt-trim-targets = Kırpılacak veya uzatılacak duvarları kalacak kısımlarından seçin; bitince Enter:
ab-keyword-done = Bitir
ab-prompt-split-point = Bölmek için duvar üzerinde bir nokta seçin veya ucundan bir mesafe yazın ya da [Boşluk]:
ab-prompt-split-end = Ölçülecek uca yakın yerden duvarı seçin:
ab-prompt-split-gap = Parçalar arasındaki boşluğun genişliğini yazın:
ab-keyword-split-gap = Boşluk
ab-prompt-merge-first = Kalacak duvarı seçin:
ab-prompt-merge-other = Ona katılacak duvarı seçin:
ab-prompt-array-count = Özgün dahil öğe sayısını yazın:
ab-prompt-array-base = Taban noktasını seçin:
ab-prompt-array-second = İkinci öğenin yerini seçin veya [Son]:
ab-prompt-array-last = Son öğenin yerini seçin veya [Aralık]:
ab-keyword-array-last = Son
ab-keyword-array-spacing = Aralık
ab-prompt-array-center = Merkezi seçin:
ab-prompt-array-angle = Öğelerin kapladığı açıyı yazın veya bir yön seçin (tam tur için Enter):

ab-cmd-no-wall-at = O noktada duvar yok. Bir duvarın üzerinden seçin.
ab-cmd-arc-wall-unsupported = Bu düzenleme yalnızca düz duvarlarda çalışır; "{ $name }" duvarı bir yaydır. Önce düzleştirin ya da taşıyın, döndürün, yansıtın veya kopyalayın.
ab-cmd-no-line-at = O noktada duvar yüzü, duvar eksen çizgisi veya döşeme kenarı yok. Birine daha yakın seçin.
ab-cmd-nothing-to-pick = O noktada seçilecek bir şey yok. { $faces ->
    [yes] Bir duvar yüzüne, döşeme kenarına, kütleye veya kolona
   *[no] Bir duvara, döşeme kenarına, aksa, referans düzlemine veya oda ayırma çizgisine
} daha yakın seçin.
ab-cmd-wall-there = Orada zaten bir duvar var.
ab-cmd-parallel = İki çizgi paralel, hiç kesişmiyor.
ab-cmd-same-wall = Aynı duvar iki kez seçildi. Başka bir duvar seçin.
ab-cmd-fixed-elsewhere = Olduğu gibi kalacak duvar, iki duvardan biri olmalı.
ab-cmd-body-join-label = Gövdeleri Birleştir
ab-cmd-body-join-description = Birbirine değen iki gövdeyi (duvar, kolon, kiriş, döşeme) birleştirir: tek gövde gibi okunur ve sayılır, önceliği olan öbürünün içinden geçer.
ab-cmd-body-separate-label = Gövdeleri Ayır
ab-cmd-body-separate-description = Birleştirilmiş iki gövdeyi ayırır. Çift ayrı bırakılmış olarak hatırlanır, çakışması yeniden sorulmaz.
ab-cmd-body-leave-label = Çakışmayı Bırak
ab-cmd-body-leave-description = Çakışan iki gövdeyi olduğu gibi bırakır ve bu çifti yeniden sormaz.
ab-cmd-body-swap-priority-label = Birleşim Önceliğini Değiştir
ab-cmd-body-swap-priority-description = Birleştirilmiş iki gövdeden hangisinin öbürünün içinden geçtiğini değiştirir.
ab-cmd-body-cut-label = Gövdeyi Kes
ab-cmd-body-cut-description = İkinci gövdenin hacmini birinciden her görünümde, metrajlarda ve aktarım dosyalarında çıkarır.
ab-cmd-body-remove-cut-label = Kesmeyi Kaldır
ab-cmd-body-remove-cut-description = Birinci gövdenin ikinciyle kesilmesini kaldırır; gövde yeniden bütün olur.
ab-cmd-body-list-label = Birleşimleri ve Çakışmaları Listele
ab-cmd-body-list-description = Birleşimleri (etkin olmayanlar ve ayrı bırakılan çiftler dahil), kesmeleri ve birleşim olmadan çakışan gövdeleri listeler.
ab-cmd-body-pair = İki farklı duvar, kolon, kiriş, döşeme ya da çatı adlandırın veya bunlardan tam ikisini seçin.
ab-cmd-bodies-apart = "{ $name }" ile "{ $other }" birbirine değmiyor; bu yüzden biri diğeriyle birleştirilemez ve diğeri tarafından kesilemez.
ab-cmd-body-fixed = "{ $name }", "{ $other }" için yer açamaz: eğik duvar, profilli duvar, eğimli döşeme ve eğimli, döndürülmüş ya da dikdörtgen olmayan kiriş yer açamaz; döşeme ve çatı yalnızca içlerinden geçen bir kolona ya da kirişe yer açar; çatı ise yer almaz.
ab-cmd-body-ring = "{ $name }" ile "{ $other }", birbirinden yer alan gövdelerin halkasını kapatırdı. Önce halkadaki bir çifti ayırın ya da önceliğini değiştirin.
ab-cmd-body-divides = "{ $other }", içinden zaten geçen gövdelerle birlikte "{ $name }" döşemesini iki parçaya ayırır: bir döşeme tek parça kalır. "{ $other }" öğesini kısaltın ya da iki döşeme çizin.
ab-cmd-not-joined = Bu iki gövdenin böyle bir birleşimi ya da kesmesi yok.
ab-cmd-wall-corner-label = Duvar Köşesi
ab-cmd-wall-corner-description = Uçları bir noktada buluşan duvarların orada nasıl birleşeceğini ayarlar: düzenleme listesindeki sırasıyla ya da bir sonrakine veya öncekine geçerek. Yalnızca o köşedeki uçlar değişir.
ab-cmd-wall-corner-list-label = Köşe Düzenlemelerini Listele
ab-cmd-wall-corner-list-description = Bir köşedeki duvarların birleşebileceği biçimleri (gönyeli, biri öbüründe duran, biri dışarıda bırakılan, birleşmeyen) yinelemesiz listeler ve köşenin hangisinde olduğunu söyler.
ab-cmd-no-corner-at = Orada iki duvar ucu buluşmuyor. Duvarların buluştuğu noktayı seçin.
ab-cmd-face-region-label = Yüzey Bölgesi
ab-cmd-face-region-description = Bir duvarın ya da döşemenin bir yüzeyinde bölge oluşturur: yüzeyin koordinatlarında kapalı bir çevre ya da yüzeyin tümü, malzemeli ya da malzemesiz. Öğe ve tipi değişmez.
ab-cmd-face-split-label = Yüzeyi Böl
ab-cmd-face-split-description = Bir yüzeyi, tüm genişliği boyunca (bir yükseklikte) ya da tüm yüksekliği boyunca (bir uzaklıkta) bir çizgiyle iki bölgeye ayırır.
ab-cmd-face-paint-label = Yüzeyi Boya
ab-cmd-face-paint-description = Bir yüzey bölgesine ya da yüzeyin tümüne kendi malzemesini verir. Boşluklar boyanmaz; boyanan alan o malzemeye sayılır.
ab-cmd-face-clear-label = Yüzey Malzemesini Kaldır
ab-cmd-face-clear-description = Bir bölgenin malzemesini kaldırır. Bölge yüzeyi bölmeye devam eder.
ab-cmd-face-set-outline-label = Bölge Çevresini Düzenle
ab-cmd-face-set-outline-description = Bir yüzey bölgesinin çevresini değiştirir; çevre verilmezse bölge yüzeyin tümüdür.
ab-cmd-face-remove-label = Yüzey Bölgesini Kaldır
ab-cmd-face-remove-description = Bir yüzey bölgesini kaldırır.
ab-cmd-face-takeoff-label = Yüzey Alanları
ab-cmd-face-takeoff-description = Bir öğenin yüzeylerini net alanları, her bölgenin alanı, boyanan alan ve kaplamadan kalanla listeler; şu anda görünmeyen bölge gizli olarak listelenir.
ab-cmd-face-outline = Bir bölgenin çevresi, kendini kesmeyen kapalı bir biçim oluşturan en az üç nokta ister.
ab-cmd-would-cut = "{ $name }" kesilirdi.
ab-cmd-would-overlap = "{ $name }", "{ $other }" duvarının içine girerdi.
ab-cmd-corner-apart = "{ $name }" ile "{ $other }" köşelerini koruyamaz: her eğri duvarın ucu kendi çemberinde kalır. Birini tek başına sürükleyin.
ab-cmd-arc-sweep = Eğri bir duvarın açısı 1° ile 337° arasında kalır.
ab-cmd-arc-radius = Yarıçap, duvarın uçları arasındaki uzaklığın en az yarısı olmalıdır.
ab-cmd-not-an-arc = Bu duvar düz. Önce ona bir yay verin.
ab-cmd-split-end = "{ $name }" duvarını orada bölmek çok kısa bir parça bırakır. Uçlarından daha uzakta seçin.
ab-cmd-split-insert = "{ $name }", "{ $wall }" duvarının bölme noktasının üzerinde. Yanından bölün ya da önce onu taşıyın.
ab-cmd-merge-refused = "{ $name }" ile "{ $other }" birleşemez: aynı doğrultuda olmalı, uç uca değmeli ve tipleri, yükseklikleri, tabanları, üstleri ve konum çizgileri aynı olmalı.
ab-cmd-array-insert = "{ $name }" yalnızca kendi duvarı boyunca dizilebilir.
ab-cmd-nothing-to-offset = Ötelenecek duvarları veya döşemeleri seçin ve çizgilerinden uzakta bir taraf seçin.
ab-cmd-roof-create-label = Çatı
ab-cmd-roof-create-description = Bir katta, seçilen duvarlardan (kenarlar duvar yüzlerini izler) veya çizilen bir taban hattından çatı oluşturur. Her kenar ya kendi açısıyla eğimlidir ya da bir kalkan duvarıdır ve bir saçak taşması vardır.
ab-cmd-roof-set-edge-label = Çatı kenarları
ab-cmd-roof-set-edge-description = Çatı kenarlarının eğimli olup olmadığını, eğimlerini ve saçak taşmalarını ayarlar.
ab-cmd-roof-move-vertex-label = Çatı noktasını taşı
ab-cmd-roof-move-vertex-description = Çatı taban hattının bir noktasını taşır; o noktadaki iki kenar duvarları izlemeyi bırakır.
ab-cmd-roof-move-edge-label = Çatı kenarını taşı
ab-cmd-roof-move-edge-description = Çatı taban hattının bir kenarını dışa veya içe taşır; duvarı izleyen kenar yeni bir ötelemeyle izlemeye devam eder.
ab-cmd-wall-attach-top-label = Üstü bağla
ab-cmd-wall-attach-top-description = Seçili duvarların üstünü üzerlerindeki çatıya veya döşemeye bağlar; üst, kalkan uçları ve kırmalar dahil, onun alt yüzünü izler.
ab-cmd-wall-detach-top-label = Üst bağını çöz
ab-cmd-wall-detach-top-description = Seçili duvarların üstünü çatıdan veya döşemeden ayırır; her duvar önceki üst kotunu geri alır.
ab-cmd-no-roof-selected = Adı verilen veya seçili bir çatı yok. Önce bir çatı seçin.
ab-cmd-roof-edge-index = Çatının bu numarada bir kenarı veya noktası yok.
ab-cmd-no-attach-target = "{ $name }" duvarının üzerinde çatı veya döşeme yok. Üzerine bir çatı yerleştirin ya da bağlanacak çatıyı veya döşemeyi belirtin.
ab-cmd-attach-target-kind = Duvar üstü yalnızca bir çatıya veya döşemeye bağlanabilir.
ab-prompt-roof-pick = { $storey } katında çatı: alanın çevresindeki duvarlara sırayla tıklayın veya kapalı bir duvar halkasının içine tıklayın, sonra Bitir'i seçin (eğim { $slope }, saçak { $overhang }).
ab-prompt-roof-start = { $storey } katında çatı: taban hattının ilk noktasını belirtin (eğim { $slope }, saçak { $overhang }).
ab-prompt-roof-next = { $storey } katında çatı: sonraki noktayı belirtin ya da bitirmek için Enter'a basın veya Kapat'ı seçin ({ $count } nokta, eğim { $slope }, saçak { $overhang }).
ab-prompt-roof-slope = Kenarların eğimi (şu an { $slope }): açı (30°), yüzde (%58) veya yükselti:yatay (1:2); yalın sayı projenin eğim birimindedir
ab-prompt-roof-overhang = Saçak taşması (şu an { $overhang })
ab-prompt-roof-base = Saçak kotunun kata göre yüksekliği
ab-keyword-roof-slope = Eğim
ab-keyword-roof-overhang = Saçak
ab-keyword-roof-base = Saçak kotu
ab-cmd-slope-invalid = Bu eğim kullanılamaz. { $low } ile { $high } arasında bir eğim yazın: açı (30°), yüzde (%58) veya yükselti:yatay (1:2).
ab-cmd-ceiling-create-label = Tavan
ab-cmd-ceiling-create-description = Bir katta, bir mahallin içine tıklayarak (sınırı mahallin duvar yüzlerindeki bölgesidir), seçilen duvarlardan ya da yaylı çizilmiş bir sınırdan; kat kotunun üstünde bir yükseklikte ve isteğe bağlı eğim okuyla tavan oluşturur.
ab-cmd-ceiling-slope-label = Tavan eğimi
ab-cmd-ceiling-slope-description = Tavana bir eğim oku verir: bir başlangıç çizgisi, bir yön ve bir eğim ya da uç yüksekliği. Düz tavanda yoktur.
ab-cmd-shaft-create-label = Şaft
ab-cmd-shaft-create-description = Çizilmiş bir izdüşümü, her biri bir kot ve ötelemeyle verilen taban ile tepe arasındaki her döşemeden, çatıdan ve tavandan geçirerek keser.
ab-cmd-vertical-opening-create-label = Düşey boşluk
ab-cmd-vertical-opening-create-description = Kendisini barındıran bir döşemede, çatıda ya da tavanda çizilmiş bir boşluk keser.
ab-cmd-opening-place-label = Duvar boşluğu
ab-cmd-opening-place-description = Kapı ya da pencere olmadan, bir duvara boyunca bir mesafede; genişlik, yükseklik, denizlik ve kemer yüksekliğiyle dikdörtgen ya da kemerli bir boşluk keser.
ab-cmd-no-ceiling-selected = Hiçbir tavan adlandırılmadı ya da seçilmedi. Önce bir tavan seçin.
ab-cmd-no-host-selected = Boşluğu barındıracak bir döşeme, çatı ya da tavan adlandırılmadı ya da seçilmedi. Önce birini seçin.
ab-prompt-ceiling-pick = { $storey } üzerinde tavan: bir mahallin ya da kapalı bir duvar halkasının içine ya da duvarlara tıklayın ({ $face ->
        [exterior] dış yüz
       *[interior] iç yüz
    }, yükseklik { $offset }, kalınlık { $thickness }). { $count } duvar seçildi; bitirmek için Enter'a basın.
ab-prompt-ceiling-start = { $storey } üzerinde tavan: sınırın ilk noktasını belirtin (yükseklik { $offset }, kalınlık { $thickness }).
ab-prompt-ceiling-next = { $storey } üzerinde tavan: sonraki noktayı belirtin ya da bitirmek için Enter'a basın veya Kapat'ı seçin ({ $count } nokta, yükseklik { $offset }).
ab-prompt-ceiling-height = Alt yüzün kata göre yüksekliği (şimdi { $offset })
ab-prompt-shaft-start = { $storey } katından şaft: izdüşümün ilk noktasını belirtin.
ab-prompt-shaft-next = { $storey } katından şaft: sonraki noktayı belirtin ya da bitirmek için Enter'a basın veya Kapat'ı seçin ({ $count } nokta).
ab-prompt-cut-start = { $floor } içinde boşluk: kesimin ilk noktasını belirtin.
ab-prompt-cut-next = { $floor } içinde boşluk: sonraki noktayı belirtin ya da bitirmek için Enter'a basın veya Kapat'ı seçin ({ $count } nokta).
ab-prompt-opening-place = { $host ->
    [none] Duvar boşluğu
   *[some] { $wall } içinde boşluk
}: bir duvara tıklayın ya da mesafe yazın ({ $width } x { $height })
ab-prompt-opening-rise = Kemer yüksekliği (dikdörtgen için 0)
ab-keyword-opening-rise = Kemer yüksekliği
ab-type-ceiling-generic = Genel tavan 20
ab-type-ceiling-grid = Asma ızgara 600 x 600
ab-type-ceiling-generated = Tavan { $mm }
ab-material-ceiling-board = Tavan levhası
ab-material-ceiling-tile = Tavan karosu
ab-prompt-arc-mid = Yay: yay üzerinde bir nokta belirtin.
ab-prompt-arc-end = Yay: yayın bitiş noktasını belirtin.
ab-keyword-arc = Yay
ab-prompt-shaft-base = Taban kotu (adı)
ab-prompt-shaft-top = Tepe kotu (adı)
ab-prompt-shaft-offset = Tepe kotundan öteleme
ab-keyword-shaft-base = Taban kotu
ab-keyword-shaft-top = Tepe kotu
ab-keyword-shaft-offset = Tepe ötelemesi

ab-cmd-last-view = Bir katın son plan görünümü silinemez. Bir katta en az bir görünüm bulunur.
ab-cmd-view-setting = "{ $name }" görünüm ayarı geçersiz: anahtar en çok 64 harf, rakam, nokta, tire ve alt çizgiden, değer en çok 4096 bayttan, bir görünüm en çok 64 ayardan oluşur.
ab-cmd-view-controlled = Görünüm "{ $field }" ayarını görünüm şablonundan alır. Şablonu değiştirin veya görünümü şablondan ayırın.
ab-cmd-view-duplicate-label = Plan Görünümünü Çoğalt
ab-cmd-view-duplicate-description = Bir plan görünümünü aralığı, ölçeği, ayrıntı düzeyi, kategori işaretleri ve gizlenen öğeleriyle yeni bir adla kopyalar.
ab-cmd-view-rename-label = Plan Görünümünü Yeniden Adlandır
ab-cmd-view-rename-description = Bir plan görünümünü yeniden adlandırır; ad, aynı katın diğer görünümlerinde kullanılmamış olmalıdır.
ab-cmd-view-delete-label = Plan Görünümünü Sil
ab-cmd-view-delete-description = Bir plan görünümünü siler. Bir katın son görünümü kalır.
ab-cmd-view-hide-label = Görünümde Gizle
ab-cmd-view-hide-description = Öğeleri yalnızca bir plan görünümünde gizler; model ve diğer görünümler değişmez.
ab-cmd-view-show-label = Görünümde Göster
ab-cmd-view-show-description = Bir plan görünümünde gizlenen öğeleri yeniden gösterir; öğe verilmezse hepsini gösterir.
ab-cmd-view-defaults-label = Varsayılan Plan Görünümlerini Oluştur
ab-cmd-view-defaults-description = Plan görünümü olmayan her kata varsayılan görünümünü verir.
ab-cmd-view-set-label = Görünüm Ayarını Değiştir
ab-cmd-view-set-description = Bir plan görünümünün tek bir ayarını değiştirir; görünümü olmayan bir kat için önce görünümünü oluşturur.
ab-cmd-view-set-setting-label = Adlandırılmış Görünüm Ayarını Değiştir
ab-cmd-view-set-setting-description = Bir görünümün adlandırılmış bir ayarını belirler veya kaldırır; görünümü olmayan bir kat için önce görünümünü oluşturur.
ab-cmd-view-override-label = Kategori Grafiğini Ayarla
ab-cmd-view-override-description = Bir görünümde veya görünüm şablonunda bir kategorinin grafiğini belirler ya da kaldırır: görünürlük, renk, çizgi kalınlığı, soluk çizim.
ab-cmd-view-filter-apply-label = Görünüm Filtresini Ayarla
ab-cmd-view-filter-apply-description = Bir görünüme veya görünüm şablonuna, değiştirdikleriyle birlikte bir filtre ekler, sırasını değiştirir veya kaldırır.
ab-cmd-filter-create-label = Yeni Görünüm Filtresi
ab-cmd-filter-create-description = Bir filtre oluşturur: baktığı kategoriler ve elemanları seçen kural.
ab-cmd-filter-set-label = Görünüm Filtresini Değiştir
ab-cmd-filter-set-description = Bir görünüm filtresinin adını, kategorilerini veya kuralını değiştirir.
ab-cmd-filter-delete-label = Görünüm Filtresini Sil
ab-cmd-filter-delete-description = Bir görünüm filtresini siler; onu kullanan görünümlerden de kalkar.
ab-cmd-template-create-label = Yeni Görünüm Şablonu
ab-cmd-template-create-description = Bir görünüm verilirse onun ayarlarından, bir görünüm şablonu oluşturur.
ab-cmd-template-set-label = Görünüm Şablonunu Değiştir
ab-cmd-template-set-description = Bir görünüm şablonunu veya belirlediği ayarları değiştirir.
ab-cmd-template-apply-label = Görünüm Şablonu Uygula
ab-cmd-template-apply-description = Görünümleri bir görünüm şablonuna bağlar veya bağlantıyı kaldırır.
ab-cmd-template-delete-label = Görünüm Şablonunu Sil
ab-cmd-template-delete-description = Bir görünüm şablonunu siler; görünümleri kendi ayarlarında kalır.
ab-cmd-style-set-label = Nesne Stilini Ayarla
ab-cmd-style-set-description = Bir kategorinin tüm görünümlerdeki rengini ve çizgi kalınlığını belirler.
ab-cmd-view-create-3d-label = Yeni 3B Görünüm
ab-cmd-view-create-3d-description = Kendi kamerası, görsel stili, kesit kutusu ve görünürlüğü olan kayıtlı bir 3B görünüm oluşturur.
ab-cmd-view-create-section-label = Yeni Kesit
ab-cmd-view-create-section-description = Plandaki bir çizgi boyunca, yönünün soluna bakan ve uzak kırpma mesafesi olan bir kesit oluşturur.
ab-cmd-view-set-line-label = Kesit Çizgisini Değiştir
ab-cmd-view-set-line-description = Bir kesitin ya da görünüşün uçlarını, kademelerini ve derinliğini değiştirir.
ab-cmd-view-create-stepped-label = Yeni Kademeli Kesit
ab-cmd-view-create-stepped-description = Kesme düzlemi noktaları arasında yana kayan, ilk parçasının soluna bakan bir kesit oluşturur.
ab-cmd-view-create-elevations-label = Yeni Cepheler
ab-cmd-view-create-elevations-description = Bir binanın, her biri sınırlarının bir yüzüne bakan dört cephesini oluşturur.
ab-cmd-view-set-camera-label = Kamerayı Görünüme Kaydet
ab-cmd-view-set-camera-description = Bir 3B görünüme kamera (göz, hedef, izdüşüm, görüş açısı) kaydeder.
ab-cmd-view-set-section-box-label = Kesit Kutusu
ab-cmd-view-set-section-box-description = Bir 3B görünümün kesit kutusunu açar veya kapatır ve köşelerini belirler; köşesiz açıldığında duvarların sınırlarını alır.
ab-cmd-view-display-label = Görünümün Gösterimini Ayarla
ab-cmd-view-display-description = Bir 3B görünümün veya görünüm şablonunun modeli nasıl göstereceğini belirler: görsel stil, kenarlar, yumuşak çizgiler, yüzeylerin saydamlığı ve siluetler.
ab-cmd-view-presentation-label = Sunumu Ayarla
ab-cmd-view-presentation-description = Bir kesitin ya da görünüşün sunumunu ayarlar: gölgeler, uzaklaştıkça solan çizgiler ve yapının çevresinde kalın çizgi.
ab-cmd-view-displace-label = Öğeleri Görünümde Kaydır
ab-cmd-view-displace-description = Öğeleri bir 3B görünümde yerlerinden uzakta çizer; model değişmez.
ab-cmd-view-lines-label = Çizgileri Farklı Çiz
ab-cmd-view-lines-description = Bir plan görünümünün, kesitin ya da görünüşün tek tek çizgilerini gizler ya da başka kalınlık, renk veya çizgi türüyle çizer; görünüm verilmezse eski hâline döner.

ab-cmd-set-create-label = Seçim Kümesi Oluştur
ab-cmd-set-create-description = Belgede adlandırılmış bir seçim kümesi kaydeder: verilen öğeler, yoksa seçili öğeler.
ab-cmd-set-update-label = Seçim Kümesini Değiştir
ab-cmd-set-update-description = Bir seçim kümesine öğe ekler veya üyelerini çıkarır.
ab-cmd-set-rename-label = Seçim Kümesini Yeniden Adlandır
ab-cmd-set-rename-description = Bir seçim kümesini yeniden adlandırır; ad diğer kümelerce kullanılmıyor olmalıdır.
ab-cmd-set-delete-label = Seçim Kümesini Sil
ab-cmd-set-delete-description = Bir seçim kümesini siler; öğeleri modelde kalır.
ab-cmd-set-select-label = Küme Üyelerini Seç
ab-cmd-set-select-description = Bir seçim kümesinin üyelerini seçer; seçimin yerine geçer veya ona eklenir.
ab-cmd-statistics-label = Model İstatistikleri
ab-cmd-statistics-description = Öğe sayılarını tür, tip ve kata göre; ayrıca görünüm, seçim kümesi ve öğe tipi sayısını bildirir.
ab-cmd-schedule-label = Miktar Çizelgesi
ab-cmd-schedule-description = Her öğeyi miktar kurallarının temel miktarlarıyla listeler: uzunluk, genişlik, yükseklik, çevre, net ve brüt alan, net ve brüt hacim.
ab-cmd-floor-slope-label = Döşeme eğimi
ab-cmd-floor-slope-description = Döşemeye bir eğim oku verir: bir başlangıç çizgisi, bir yön ve bir eğim ya da uç yüksekliği. Düz döşemede yoktur.
ab-cmd-floor-slope-edge-label = Kenardan döşeme eğimi
ab-cmd-floor-slope-edge-description = Döşemeyi, üst kotta kalan sınır kenarlarından biri boyunca eğimlendirir.
ab-cmd-floor-slope-points-label = Üç noktayla döşeme eğimi
ab-cmd-floor-slope-points-description = Döşemeyi, üst yüzü verilen üç kottan geçecek biçimde eğimlendirir.
ab-cmd-floor-edge-create-label = Döşeme kenarı
ab-cmd-floor-edge-create-description = Seçilen döşeme kenarları boyunca bir profili süpürür (döşeme kenarı, bordür, damlalık); köşelerde gönyelenir ve kenarlar değişince döşemeyi izler.
ab-cmd-floor-edge-edit-label = Döşeme kenarını düzenle
ab-cmd-floor-edge-edit-description = Bir döşeme kenarının profilini ya da kenarlarını değiştirir.
ab-cmd-roof-extrusion-create-label = Ekstrüzyonla çatı
ab-cmd-roof-extrusion-create-description = Düşey bir düzlemde çizilen açık bir profili bir başlangıç ve bir bitiş uzaklığı arasında ekstrüde ederek çatı oluşturur; tipinin katmanları profile dik ötelenir.
ab-cmd-vault-create-label = Tonoz
ab-cmd-vault-create-description = Beşik tonoz yapar: iki nokta arasındaki açıklığın üzerinde bir kemer, uzunluğu boyunca uzatılır.
ab-cmd-dome-create-label = Kubbe
ab-cmd-dome-create-description = Bir dairenin üzerine kubbe yapar: yarım kemer orta noktasının çevresinde döndürülür.
ab-prompt-vault-from = Tonoz: kemerin bir yanını tıklayın.
ab-prompt-vault-across = Öbür yanını tıklayın: geçtiği açıklık.
ab-prompt-vault-to = Tonozun nereye kadar uzandığını tıklayın.
ab-prompt-vault-height = Üzengi hattının kottan yüksekliği
ab-prompt-vault-rise = Kemerin üzengi hattından yükselmesi
ab-prompt-dome-center = Kubbe: orta noktasını tıklayın.
ab-prompt-dome-edge = Kenarında bir nokta tıklayın.
ab-cmd-roof-extrusion-edit-label = Ekstrüzyonla çatıyı düzenle
ab-cmd-roof-extrusion-edit-description = Ekstrüzyonla çatının düzlemini, profilini ya da ekstrüzyon uzaklıklarını değiştirir.
ab-cmd-railing-create-label = Korkuluk
ab-cmd-railing-create-description = Çizgi ve yaylardan oluşan bir yol boyunca ya da bir merdiven veya rampaya bağlı olarak, onu izleyen bir korkuluk oluşturur. Tip yüksekliği, tutamağı, balusterleri ve dikmeleri verir; uç uzantıları ve sürekli tutamak korkulukta ayarlanır.
ab-cmd-railing-type-define-label = Korkuluk Tipi
ab-cmd-railing-type-define-description = Bir korkuluk tipi oluşturur ya da adı verileni düzenler: yükseklik, tutamak ve baluster profilleri, baluster aralığı, dikme boyutu, korkuluk yüksekliği ve köşe birleşimi.
ab-cmd-ramp-create-label = Rampa
ab-cmd-ramp-create-description = Eğimli kolun ayağından ve ucundan düz bir rampa oluşturur; sahanlıklar, genişlik, kalınlık ve biçim verilebilir. Eğim yükseklik farkından ve uzunluktan çıkar; tipinin en büyük eğimini aşması bir uyarıdır. Seçilen yanlara korkuluk yapılır; üstteki kata varan rampa o döşemede boşluk açar.
ab-cmd-ramp-type-define-label = Rampa Tipi
ab-cmd-ramp-type-define-description = Bir rampa tipi oluşturur ya da adı verileni düzenler: en büyük eğim ve kalınlık.
ab-cmd-ramp-set-run-label = Rampa Kolu
ab-cmd-ramp-set-run-description = Bir rampanın bir kolunu değiştirir: uzunluğunu, sahanlığını, dönüşünü ya da kendi eğimini; ya da kolu kaldırır. Bir kolun eğimini değiştirmek kendisinden sonraki kolların kotlarını oynatır, öncekilere dokunmaz.
ab-cmd-ramp-add-run-label = Rampaya Kol Ekle
ab-cmd-ramp-add-run-description = Bir rampanın son kolundan sonra, öncesindeki sahanlığın ortasında dönen, kendi uzunluğu, sahanlığı ve istenirse eğimi olan bir kol ekler.
ab-cmd-ramp-move-end-label = Rampa Ucunu Taşı
ab-cmd-ramp-move-end-description = Bir rampanın ayağını (ilk kolun ucu yerinde kalır) ya da ilk eğimli kolunun ucunu (ayak yerinde kalır) taşır; kol döner ve uzar, üzerindeki korkuluklar izler.
ab-cmd-railing-move-point-label = Korkuluk Noktasını Taşı
ab-cmd-railing-move-point-description = Yol boyunca bir korkuluğun yolunun bir noktasını planda yeni bir yere taşır; yüksekliği kalır.
ab-prompt-railing-first = Korkuluk: yolun ilk noktasını belirtin.
ab-prompt-railing-next = Korkuluk ({ $count } nokta): sonraki noktayı belirtin ya da bitirmek için Enter'a basın.
ab-keyword-railing-done = Bitir
ab-prompt-ramp-start = Rampa: eğimli kolun ayağını belirtin.
ab-prompt-ramp-end = Rampa: eğimli kolun ucunu belirtin.
ab-prompt-ramp-boundary = Rampa çizimi (sınırın { $count } noktası): sonraki noktayı belirtin ya da bitirmek için Enter'a basın.
ab-keyword-ramp-sketch = Çizim
ab-cmd-no-work-plane = Çalışma düzlemi için bir kot, aks, referans düzlemi, duvar, döşeme ya da tavan (adını verin veya seçin) ya da aynı doğru üzerinde olmayan üç nokta gerekir.
ab-cmd-no-line = Başlangıç ve bitiş noktalarını ya da çizgisi alınacak bir duvarı verin.
ab-cmd-grid-create-label = Aks
ab-cmd-grid-create-description = İki noktadan, bir duvarın eksenlerinden ya da ardışık duvarlardan düz, yay biçiminde veya bir nokta dizisi boyunca çok parçalı aks çizer. Etiket bir öncekini izler: 1, 2, 3 ya da A, B, C ya da A.1, A.2.
ab-cmd-reference-plane-create-label = Referans düzlemi
ab-cmd-reference-plane-create-description = Sınırlı ya da sınırsız, adlandırılmış düşey bir referans düzlemi yapar; güçlü, zayıf ya da yok olan gücü yakalamanın bulup bulmayacağını belirler.
ab-cmd-work-plane-set-label = Çalışma düzlemi
ab-cmd-work-plane-set-description = Bir kotu, aksı, referans düzlemini, bir duvarın, döşemenin ya da tavanın yüzünü ya da üç noktayı etkin çalışma düzlemi yapar ve gösterir.
ab-cmd-work-plane-show-label = Çalışma düzlemini göster
ab-cmd-work-plane-show-description = Etkin çalışma düzlemini gösterir ya da gizler.
ab-cmd-datum-set-extent-label = Datum uzantısı
ab-cmd-datum-set-extent-description = Bir aksın hangi kotlar arasında uzandığını ve her ucun baş işaretini gösterip göstermediğini ayarlar.
ab-cmd-datum-set-view-extent-label = Görünümlerde aks uzantısı
ab-cmd-datum-set-view-extent-description = Aks uçlarını yalnızca seçilen plan görünümlerinde içeri çeker ya da dışarı iter, baş işaretlerini gösterir veya gizler; bu ayarları bir görünümden diğerlerine kopyalar. Aksın kendisi değişmez.
ab-prompt-section-start = Kesit: kesit çizgisinin başlangıcını belirtin.
ab-prompt-section-end = Kesit: kesit çizgisinin sonunu belirtin; kesit soluna bakar.
ab-prompt-grid-start = Aks: başlangıç noktasını belirtin.
ab-prompt-grid-end = Aks: bitiş noktasını belirtin.
ab-prompt-reference-plane-start = Referans düzlemi: ilk noktayı belirtin.
ab-prompt-reference-plane-end = Referans düzlemi: ikinci noktayı belirtin.
ab-type-wall-curtain = Giydirme Cephe
ab-type-wall-stacked = Katmanlı duvar
ab-cmd-curtain-type-label = Giydirme Cephe Tipi
ab-cmd-curtain-type-description = Giydirme cephe tipi oluşturur ya da düzenler: iki yöndeki ızgara kuralları, sistem paneli ile ara, kenar ve köşe doğramaları; tipin bütün giydirme cepheleri onunla birlikte değişir.
ab-cmd-curtain-grid-add-label = Izgara Çizgisi Ekle
ab-cmd-curtain-grid-add-description = Giydirme cepheye dikey ya da yatay bir ızgara çizgisi ekler; bütün duvar boyunca veya tek bir parça boyunca.
ab-cmd-curtain-grid-remove-label = Izgara Parçasını Kaldır
ab-cmd-curtain-grid-remove-description = Giydirme cephenin bir ızgara çizgisini ya da bir parçasını kaldırır; yanındaki gözler birleşir.
ab-cmd-curtain-grid-move-label = Izgara Çizgisini Taşı
ab-cmd-curtain-grid-move-description = Giydirme cephenin bir ızgara çizgisini taşır ya da olduğu yere sabitler; ızgara kuralı değişse de yerinde kalır.
ab-cmd-curtain-panel-label = Panel Ata
ab-cmd-curtain-panel-description = Giydirme cephenin bir gözüne camlı, dolu ya da boş panel ya da kapı veya pencere verir; seçimi temizler.
ab-cmd-curtain-schedule-label = Giydirme Cephe Çizelgesi
ab-cmd-curtain-schedule-description = Bir ya da tüm giydirme cephelerin panellerini (anahtar, tür, tip, boyut, alan, değiştirilmiş mi) ve doğramalarını (anahtar, rol, profil, boyut, uzunluk) çizelge ve çıktılar için listeler; türetilir, saklanmaz.
ab-cmd-curtain-wall-label = Giydirme Cephe
ab-cmd-curtain-wall-description = Bir kata iki noktalı bir eksen çizgisinden giydirme cephe yerleştirir; tip verilmedikçe belgedeki ilk giydirme cephe tipini kullanır.

## Döşeme eğimi, ekstrüzyonla çatı ve seçim kümesi komutlarının istemleri
ab-prompt-floor-slope-from = Döşeme eğimi: okun başlangıcını belirtin (döşeme oradaki oka dik çizgi boyunca üst kotunu korur).
ab-prompt-floor-slope-to = Döşeme eğimi: okun ucunu belirtin (döşemenin yükseldiği yön).
ab-prompt-floor-slope-value = Döşeme eğimi: eğimi yazın: açı (2°), yüzde (2%) veya yükselti:yatay (1:50); yalın sayı projenin eğim birimindedir.
ab-prompt-roof-extrusion-plane-start = Ekstrüzyonla çatı: profilin çizildiği düşey düzlemin ilk noktasını belirtin.
ab-prompt-roof-extrusion-plane-end = Ekstrüzyonla çatı: düzlemin yatay ekseni üzerinde ikinci bir nokta belirtin.
ab-prompt-roof-extrusion-profile = Ekstrüzyonla çatı: profilin sonraki noktasını u,z olarak yazın (düzlem ekseni boyunca, kotun üstündeki yükseklik) veya bitirmek için Enter'a basın ({ $count } nokta).
ab-keyword-roof-extrusion-done = Bitir
ab-prompt-roof-extrusion-end = Ekstrüzyonla çatı: ekstrüzyonun düzlemden derinliğini yazın (eksi değer diğer tarafa gider).
ab-prompt-set-name = Yeni seçim kümesinin adı (seçili elemanlar üyeleri olur):
ab-prompt-set-select = Seçilecek seçim kümesinin adı ({ $count } küme; Enter ilkini alır):
ab-cmd-set-unknown = Bu adda bir seçim kümesi yok. Önce bir seçim kümesi kaydedin veya mevcut birinin adını yazın.
ab-cmd-coordinates-set-label = Proje Konumu
ab-cmd-coordinates-set-description = Proje başlangıç noktasını, ölçüm noktasını, gerçek kuzeyi ve jeodezik referansı (koordinat sistemi, doğu, kuzey, yükseklik, ölçek) ayarlar. Hiçbir öğe yer değiştirmez; yalnızca bir nokta için bildirilen koordinatlar değişir. Değer verilmezse projeyi seçer; özellikler panosu aynı alanları listeler.
ab-cmd-coordinates-query-label = Koordinatlar
ab-cmd-coordinates-query-description = Bir noktayı iç, proje, ölçüm ve harita koordinatlarında bildirir.
ab-cmd-measure-label = Ölç
ab-cmd-measure-description = Noktalar arasındaki uzaklıkları, açıları ve çevreledikleri alanı bildirir; hiçbir şey oluşturmaz.
ab-prompt-coordinates-point = Koordinatlar: bir nokta seçin.
ab-cmd-coordinates-recenter-label = Modeli Merkezle
ab-cmd-coordinates-recenter-description = Tüm modeli proje başlangıç noktası ve ölçüm noktasıyla birlikte, ölçüm noktası iç orijine gelecek biçimde taşır. Her öğenin harita koordinatları aynı kalır.
ab-cmd-stair-create-sketch-label = Çizimle merdiven
ab-cmd-stair-create-sketch-description = Çizilen kol çizgileri boyunca merdiven oluşturur: her çizgi için bir düz kol, basamaklar çizgi uzunluklarıyla orantılı paylaştırılır, her iki kol arasında bir sahanlık yapılır; kurallar ve çıktılar bileşen merdivenlerle aynıdır.
ab-cmd-elevator-create-label = Asansör
ab-cmd-elevator-create-description = Bir asansör yerleştirir: taban ve üst kotu arasında geçtiği döşemeleri kesen, hizmet verdiği kotlarda duran bir kabin ve kuyu; her durakta bir kat kapısı bulunur.
ab-cmd-dormer-create-label = Çatı penceresi
ab-cmd-dormer-create-description = Bir çatıya beşik ya da tek eğimli çatı penceresi yerleştirir: çatıda bir açıklık, ön ve yan duvarları ve kendi küçük çatısı; tek bir takım olarak çatıyla birlikte gider.
ab-cmd-skylight-create-label = Çatı ışıklığı
ab-cmd-skylight-create-description = Çatının eğimine bir ışıklık yerleştirir: çatıda bir açıklık, onu çevreleyen kasa ve cam; tek bir eleman olarak çatıyla birlikte taşınır.
ab-cmd-roof-edge-create-label = Çatı kenarı
ab-cmd-roof-edge-create-description = Bir çatının eğimli kenarları boyunca saçak silmesi ya da oluk profili süpürür; köşelerde gönyelenir ve çatının kenarları değişince çatıyı izler.
ab-cmd-insert-rehost-label = Ana Elemanı Değiştir
ab-cmd-insert-rehost-description = Kapı, pencere ve duvar boşluklarını tek adımda başka bir duvara taşır; planda yerlerini ya da verilen mesafeyi korur; sonuç duvarın dışında kalırsa ya da başka bir boşluğun yoluna girerse reddedilir.
ab-cmd-insert-rooms-label = Kapı ve Pencere Mahalleri
ab-cmd-insert-rooms-description = Kapı ve pencerelerin her iki yanındaki mahalli bildirir: kapının uzaklaştığı ve açıldığı mahal ile pencerenin mahalli. Mahallerden ve duvarlardan türetilir; hiçbir şey saklanmaz.
ab-cmd-dormer-opening-create-label = Çatı çıkması boşluğu
ab-cmd-dormer-opening-create-description = Seçilen çatı çıkması duvarlarının çatıyla buluştuğu yerde çatıyı keser: boşluk duvar yüzlerini izler, duvarlar halka oluşturmuyorsa çatı tarafından kapatılır ve duvarlarla birlikte hareket eder.
ab-cmd-project-set-units-label = Görüntüleme Birimleri
ab-cmd-project-set-units-description = Uzunluk, alan, hacim, açı ve eğimin görüntüleme birimini, ondalık basamağını ve yuvarlama adımını belirler. Saklanan değerler SI birimlerinde kalır; yalnızca değerlerin gösterimi ve yazılan sayının okunuşu değişir. Değer verilmezse projeyi seçer; özellikleri aynı alanları listeler.
ab-cmd-project-set-info-label = Proje Bilgisi
ab-cmd-project-set-info-description = Proje bilgisini belirler: ad, numara, işveren, adres, durum, yayın tarihi, yazar, kuruluş, açıklama, uzun ad ile yapının kullanım tipi, yapım yılı ve yapım yöntemi. Boş metin alanı temizler. IFC dışa aktarımı bu değerleri yazar. Değer verilmezse projeyi seçer; özellikleri aynı alanları listeler.
ab-cmd-template-invalid = Dosya bir şablon değil: site, yapı ve kat içeren bir proje yok ya da bir ArchBuilder belgesi değil.
ab-cmd-template-target-has-elements = Şablondan proje, elemanı olmayan bir belgede başlatılır. Bu belgede { $count } eleman var; yeni bir belge kullanın.
ab-cmd-project-purge-label = Kullanılmayanları Temizle
ab-cmd-project-purge-description = Hiçbir elemanın kullanmadığı eleman tiplerini, yalnızca onların kullandığı tiplerle birlikte, tek geri alınabilir adımda kaldırır; bir türün son tipi kalır. Önizleme ile yalnızca listeler ve her birinin neden kullanılmadığını söyler.
ab-cmd-variable-create-label = Yeni Değişken
ab-cmd-variable-create-description = Bir belge değişkeni ekler: diğer formüllerin tanımlayıcısıyla okuduğu adlandırılmış bir değer ya da formül.
ab-cmd-variable-set-label = Değişkeni Ayarla
ab-cmd-variable-set-description = Bir belge değişkenine yeni bir değer ya da formül verir; onu okuyan her şey yeniden hesaplanır.
ab-cmd-variable-rename-label = Değişkeni Yeniden Adlandır
ab-cmd-variable-rename-description = Bir belge değişkenini yeniden adlandırır; yeni formül tanımlayıcısı onu okuyan her formüle yazılır.
ab-cmd-variable-delete-label = Değişkeni Sil
ab-cmd-variable-delete-description = Hiçbir formülün okumadığı bir belge değişkenini siler.
ab-cmd-variable-list-label = Değişkenleri Listele
ab-cmd-variable-list-description = Belge değişkenlerini formülleri ve değerleriyle listeler.
ab-cmd-parameter-create-label = Yeni Proje Parametresi
ab-cmd-parameter-create-description = Eleman kategorilerine (varsayılan olarak seçimdekilere) bağlı, her elemanda ya da tipinde ayarlanan bir proje parametresi ekler.
ab-cmd-parameter-update-label = Proje Parametresini Değiştir
ab-cmd-parameter-update-description = Bir proje parametresinin kapsamını, kategorilerini, grubunu, sırasını, varsayılanını ya da kuralını değiştirir; kayıtlı değerler korunur.
ab-cmd-parameter-rename-label = Proje Parametresini Yeniden Adlandır
ab-cmd-parameter-rename-description = Bir proje parametresini yeniden adlandırır; yeni formül tanımlayıcısı onu okuyan her formüle yazılır.
ab-cmd-parameter-delete-label = Proje Parametresini Sil
ab-cmd-parameter-delete-description = Başka hiçbir formülün okumadığı bir proje parametresini değerleriyle birlikte siler.
ab-cmd-parameter-set-label = Parametre Değerini Ayarla
ab-cmd-parameter-set-description = Elemanlara ya da tiplere bir proje parametresi için değer ya da formül verir veya kendi değerlerini kaldırır.
ab-cmd-parameter-list-label = Proje Parametrelerini Listele
ab-cmd-parameter-list-description = Proje parametrelerini ve elemanlarla tiplerin değerlerini listeler.
ab-prompt-variable-name = Yeni değişkenin adı:
ab-prompt-variable-formula = Değişkenin değeri ya da formülü (diğer değişkenler tanımlayıcılarıyla):
ab-prompt-data-type = Veri tipi (length, area, volume, angle, slope, number, integer, boolean, text, enumeration, material, family_type):
ab-prompt-parameter-name = Yeni proje parametresinin adı (seçili elemanların kategorilerine bağlanır):
ab-cmd-family-manifest-label = Paket bildirimini ayarla
ab-cmd-family-manifest-description = Bir aile paketinin adını, sürümünü, lisansını, kaynağını, yazarını ve bağımlılıklarını ayarlar.
ab-cmd-family-publish-label = Aileyi yayımla
ab-cmd-family-publish-description = Tüm sınama durumları geçtikten sonra bir aile tanımını paketin yeni sürümü olarak yayımlar.
ab-cmd-family-check-label = Aile paketini denetle
ab-cmd-family-check-description = Paketin neden reddedileceğini bildirir: sağlama toplamları, metinler, sınama durumları ve bağımlılıklar.
ab-cmd-family-load-label = Aile yükle
ab-cmd-family-load-description = Aile tanımlarını ve tiplerini bir paketten ya da başka bir belgeden projeye, geri alınabilir tek adımda kopyalar.
ab-cmd-family-load-preview-label = Aile yüklemeyi önizle
ab-cmd-family-load-preview-description = Projeyi değiştirmeden, bir yüklemenin hangi aileleri ve tipleri ekleyeceğini, tutacağını, değiştireceğini, yeniden adlandıracağını ve hangilerinin çakıştığını bildirir.
ab-cmd-family-update-label = Aileyi güncelle
ab-cmd-instance-set-label = Yerleştirilmiş aile örneğini düzenle
ab-cmd-instance-set-description = Yerleştirilmiş bir bileşeni ya da ana elemana bağlı örneği değiştirir: adını, yerleşimini ve ailesinin örnek değerlerini (formül ya da sabit; boş değer temizler); geri alınabilir tek adımdır.
ab-cmd-family-update-description = Yüklü bir aileyi daha yeni bir sürüme taşır; değerleri parametre tanımlayıcısına göre, kaldırılan ya da türü değişen parametreleri eşlemeyle taşır; geri alınabilir tek adımdır.
ab-cmd-family-update-preview-label = Aile güncellemesini önizle
ab-cmd-family-commit-label = Aile düzenlemesini kaydet
ab-cmd-family-commit-description = Düzenlenmiş aile tanımını bir sonraki sürüm olarak yayımlar (değişikliğe göre yama, küçük ya da büyük sürüm) ve etkilediği tipleri ve örnekleri bildirir; aile adı verilmezse yeni aile olarak yüklenir. Geri alınabilir tek adımdır.
ab-cmd-family-update-preview-description = Projeyi değiştirmeden, kaldırılan, eklenen ve türü değişen parametreleri, değişecek değerleri ve başarısız olacak örnekleri bildirir.
ab-cmd-component-place-label = Bileşen
ab-cmd-component-place-description = Bir aile tipinin örneğini bir kata yerleştirir.
ab-prompt-family-package = Ailelerin yükleneceği paket ya da belge
ab-prompt-component-type = Aile tipi
ab-prompt-component-point = Yerleştirme noktası

ab-cmd-family-insert-place-label = Konaklı bileşen
ab-cmd-family-insert-place-description = Bir aile tipinin örneğini bir ev sahibi öğeye yerleştirir; ana öğeyi kesen bir aile onu keser.

ab-prompt-family-insert-type = Aile tipi
ab-cmd-group-create-label = Grup oluştur
ab-cmd-group-create-description = Seçimden bir grup tanımı oluşturur; duvarların açıklıklarını, bileşenleri ve mahalleri da içerir. Seçim olduğu gibi kalır.
ab-cmd-group-place-label = Grup yerleştir
ab-cmd-group-place-description = Grup örneğini başvuru noktası, döndürme ve ayna ile yerleştirir; grubun her seviyesini aynı binanın bir katına eşler.
ab-cmd-group-edit-label = Grubu düzenle
ab-cmd-group-edit-description = Bir örneğin değişikliklerini grup tanımına yazar ve her örneği günceller.
ab-cmd-group-exclude-label = Gruptan çıkar
ab-cmd-group-exclude-description = Bir grup örneğinin öğelerini dışarıda bırakır ya da yeniden ekler.
ab-cmd-group-exception-label = Grup istisnası ayarla
ab-cmd-group-exception-description = Bir örneğin bir öğesi için tuttuğu adı, mahal numarasını ya da kaymayı ayarlar ya da temizler.
ab-cmd-group-separate-label = Grubu ayır
ab-cmd-group-separate-description = Bir grup örneğini yeni kimliklere sahip sıradan öğelere dönüştürür.
ab-cmd-group-delete-label = Grup tanımını sil
ab-cmd-group-delete-description = Örneği olmayan bir grup tanımını siler.
ab-cmd-group-kind-unsupported = Bir grup { $kind } içeremez. Açıklıkları olan duvarlar, aile bileşenleri ve mahaller gruplanabilir.
ab-cmd-group-in-use = Grubun örnekleri var. Önce onları ayırın ya da silin.
ab-cmd-group-edited = "{ $name }" grup örneğinin ürettiği bir öğe doğrudan değiştirildi. Grubu düzenleyin, öğeyi örnekten çıkarın ya da örneği ayırın.
ab-cmd-group-piece = "{ $name }" grubunun bir duvarı bölündü ve "{ $wall }" parçası grubun öğesi değil: bu düzenleme alınırsa diğer bütün örneklerde yalnızca kısa duvar kalır. Parçaları yeniden birleştirin ya da örneği ayırın.
ab-cmd-group-level-mapped = Bir grup örneği bu katı eşliyor. Katı kaldırmadan önce örneği ayırın.
ab-prompt-group = Grup adı ya da kimliği
ab-prompt-group-origin = Grubun başvuru noktasını seçin
ab-prompt-family-insert-point = Ana duvar: bir duvara tıklayın, sonra üzerindeki mesafeyi girin (kanat yönü ve yüzü tuşlarla çevrilir)
ab-cmd-audit-label = Modeli denetle
ab-cmd-audit-description = Belgenin her başvurusunu ve her şema sürümünü denetler ve bulduklarını bildirir. Hiçbir şeyi değiştirmez.
ab-cmd-audit-repair-label = Modeli onar
ab-cmd-audit-repair-description = Denetimin onarabileceği başvuruları tek bir adımda temizler; temizlediği alanları ve kalan bulguları bildirir.
ab-cmd-performance-label = Model başarımı
ab-cmd-performance-description = Belgenin tablo bazında saklanan boyutunu, en çok yer tutan öğe tiplerini ve her öğe türünün ölçülen yeniden üretim süresini bildirir.

# Plan görünümü ek açıklamaları
ab-cmd-annotation-mixed = Seçimde ek açıklamalar ve model öğeleri birlikte var. Ek açıklamalar görünüme aittir; modelden ayrı düzenleyin.
ab-cmd-annotation-anchor-unresolved = Bir bağlantı noktasının öğesi yok veya öğede böyle bir nokta yok.
ab-cmd-annotation-anchors = Ek açıklamanın bağlantı noktası sayısı bu değişiklik için uygun değil.
ab-cmd-annotation-other-storey = Bir bağlantı noktası, görünümün katından başka bir katın öğesinde.
ab-cmd-annotation-text-empty = Metin boş olamaz.
ab-cmd-annotation-tag-target = Bu öğe etiketlenemez.
ab-cmd-annotation-dimension-label = Ölçü
ab-cmd-annotation-dimension-description = Bir plan görünümünde bağlantı noktaları arasında ölçü çizer: hizalı, doğrusal, açı, yarıçap, çap ya da yay uzunluğu. Değer, bağlantı noktalarının güncel geometrisinden ölçülür; öğeleri izler.
ab-cmd-annotation-wall-dimension-label = Duvar Ölçüsü
ab-cmd-annotation-wall-dimension-description = Bir duvarı, kapıları, pencereleri, boşlukları ve onu kesen duvarlar üzerinden tek zincir olarak ölçülendirir.
ab-cmd-annotation-text-label = Metin Notu
ab-cmd-annotation-text-description = Plan görünümüne, isteğe bağlı olarak bir öğeyi veya noktayı gösteren düz çizgiyle metin notu yerleştirir.
ab-cmd-annotation-tag-label = Etiket
ab-cmd-annotation-tag-description = Bir öğeyi işareti ve tipiyle ya da değerlerinden oluşan bir şablonla etiketler.
ab-cmd-annotation-spot-label = Nokta Kotu
ab-cmd-annotation-spot-description = Bir kesit ya da görünüşteki bir noktanın, ya da bir planda noktanın altındaki döşemenin kotunu yazar; modeli izler.
ab-cmd-annotation-tag-all-label = Tümünü Etiketle
ab-cmd-annotation-tag-all-description = Bir plan görünümünde etiketi olmayan her kapıyı ve pencereyi ya da bir kategorinin her öğesini etiketler.
ab-cmd-annotation-set-label = Ek Açıklamayı Değiştir
ab-cmd-annotation-set-description = Bir ek açıklamanın metnini, kaydırmasını, yönünü, sarma genişliğini veya konumunu değiştirir. Ölçünün yerine geçen metin işaretli gösterilir ve geometriyi hiç değiştirmez.
ab-cmd-annotation-reattach-label = Ek Açıklamayı Yeniden Bağla
ab-cmd-annotation-reattach-description = Bir ek açıklamaya, örneğin öğesi silindikten sonra, yeni bağlantı noktası seçer. Hiçbir bağlantı noktası kendiliğinden yeniden bağlanmaz.
ab-cmd-annotation-delete-label = Ek Açıklamaları Sil
ab-cmd-annotation-delete-description = Bir plan görünümünün ek açıklamalarını siler; model değişmez.
ab-prompt-annotation-wall = Ölçülendirilecek duvar: bir duvara tıklayın.
ab-prompt-annotation-tag = Etiket: bir öğeye tıklayın.
ab-prompt-annotation-text-point = Metin notu: metnin başlayacağı yere tıklayın.
ab-prompt-annotation-text-body = Metin notu: metni yazın.
ab-prompt-annotation-dimension-first = Ölçü: ilk noktaya tıklayın.
ab-prompt-annotation-dimension-second = Ölçü: ikinci noktaya tıklayın.
ab-prompt-annotation-dimension-line = Ölçü: ölçü çizgisinin geçeceği yere tıklayın.
ab-cmd-sheet-create-label = Paftayı Oluştur
ab-cmd-sheet-create-description = Numara ve adla, ISO kâğıdında (A0–A4) ya da milimetre cinsinden özel boyutta bir pafta oluşturur.
ab-cmd-sheet-set-label = Paftayı Değiştir
ab-cmd-sheet-set-description = Bir paftanın numarasını, adını, tarihini ya da kâğıt boyutunu değiştirir.
ab-cmd-sheet-delete-label = Paftayı Sil
ab-cmd-sheet-delete-description = Bir paftayı görünüm pencereleriyle birlikte siler; görünümler projede kalır.
ab-cmd-sheet-place-view-label = Görünümü Paftaya Yerleştir
ab-cmd-sheet-place-view-description = Plan görünümünü, kesiti ya da cepheyi görünümün kendi ölçeğinde bir paftaya yerleştirir. Bir görünüm yalnızca tek paftadadır.
ab-cmd-sheet-set-view-label = Görünüm Penceresini Değiştir
ab-cmd-sheet-set-view-description = Bir görünüm penceresini paftada taşır ya da başlığını değiştirir.
ab-cmd-sheet-remove-view-label = Görünümü Paftadan Kaldır
ab-cmd-sheet-remove-view-description = Bir görünüm penceresini paftasından kaldırır; görünüm projede kalır.
ab-cmd-sheet-place-item-label = Paftaya Çizelge ya da Simge Yerleştir
ab-cmd-sheet-place-item-description = Bir çizelgeyi tablo olarak, bir kuzey oku ya da ölçek çubuğunu paftaya yerleştirir. Ölçek çubuğu aynı paftadaki bir görünüm penceresinin ölçeğini gösterir.
ab-cmd-sheet-set-item-label = Pafta Öğesini Değiştir
ab-cmd-sheet-set-item-description = Bir çizelgeyi, kuzey okunu ya da ölçek çubuğunu paftada taşır ya da boyutunu değiştirir.
ab-cmd-sheet-remove-item-label = Öğeyi Paftadan Kaldır
ab-cmd-sheet-remove-item-description = Bir çizelgeyi, kuzey okunu ya da ölçek çubuğunu paftasından kaldırır; çizelge ve görünüm penceresi projede kalır.
ab-cmd-sheet-paper = Kâğıt A0–A4 aralığında bir ISO boyutu değil. Özel boyut için milimetre cinsinden genişlik ve yükseklik verin.
ab-cmd-sheet-size-invalid = Pafta boyutu birlikte verilen bir genişlik ve yükseklikten oluşur; her biri 50 ile 5000 milimetre arasındadır.
ab-cmd-schedule-place-all-label = Listeleri Paftalara Yerleştir
ab-cmd-schedule-place-all-description = Listeler oluşturur ve tam yazı boyunda, gerektiği kadar paftaya yan yana yerleştirir.
ab-cmd-schedule-create-label = Çizelge Oluştur
ab-cmd-schedule-create-description = Öğe, pafta, görünüm veya revizyon çizelgesini kaydeder: sütunlarını, süzgecini, sıralamasını, gruplamasını ve renk kurallarını.
ab-cmd-schedule-update-label = Çizelgeyi Değiştir
ab-cmd-schedule-update-description = Bir çizelgenin adını, sütunlarını, süzgecini, sıralamasını, gruplamasını, satır biçimini veya renk kurallarını değiştirir.
ab-cmd-schedule-delete-label = Çizelgeyi Sil
ab-cmd-schedule-delete-description = Bir çizelgeyi siler; öğeleri modelde kalır.
ab-cmd-bill-create-label = Keşif Özeti Oluştur
ab-cmd-bill-create-description = Modelin birim fiyatlı keşfini oluşturur: modeldeki her iş türü için miktarı ölçülen, birim fiyatı doldurulacak bir poz ve bunları listeleyen çizelge.
ab-cmd-work-item-save-label = Pozu Kaydet
ab-cmd-work-item-save-description = Keşifteki bir pozu oluşturur veya değiştirir: numarası, tanımı, birimi, birim fiyatı, neyi ölçtüğü, süzgeci ve katsayısı.
ab-cmd-work-item-delete-label = Pozları Sil
ab-cmd-work-item-delete-description = Keşif özetinden poz siler. Model değişmez.
ab-cmd-schedule-set-cell-label = Çizelge Hücresini Düzenle
ab-cmd-schedule-set-cell-description = Bir çizelge sütununun bazı öğeler için değerini değiştirir. Öğelerin tipinin belirlediği bir değer tipi değiştirir, böylece tipin her öğesi değişir; sonuç kaç öğenin değiştiğini söyler.
ab-cmd-schedule-table-label = Çizelge Tablosu
ab-cmd-schedule-table-description = Bir çizelgenin modelden türetilen satırlarını, hücrelerini ve toplamlarını döndürür.
ab-cmd-schedule-select-label = Çizelge Satırını Seç
ab-cmd-schedule-select-description = Bir çizelge satırının öğelerini seçer.
ab-cmd-schedule-export-csv-label = Çizelgeyi CSV Olarak Dışa Aktar
ab-cmd-schedule-export-csv-description = Bir çizelgeyi CSV dosyası olarak yazar; dosya verilmezse CSV metnini döndürür.
ab-cmd-schedule-unknown = "{ $name }" kimlikli veya adlı bir çizelge yok.
ab-cmd-schedule-row-unknown = Çizelgede { $row } numaralı satır yok.
ab-cmd-schedule-cell-computed = "{ $column }" sütunu başka sütunlardan hesaplanır ve düzenlenemez. Bunun yerine formülünü değiştirin.
ab-cmd-schedule-cell-derived = "{ $column }" sütunu modelden ölçülür ve çizelgede düzenlenemez. Bunun yerine öğeleri veya tiplerini düzenleyin.
ab-cmd-duct-create-label = Hava kanalı
ab-cmd-duct-create-description = Noktalar boyunca dikdörtgen, yuvarlak ya da oval kesitli, yalıtımlı ve astarlı, bir sisteme bağlı hava kanalı oluşturur.
ab-cmd-pipe-create-label = Boru
ab-cmd-pipe-create-description = Noktalar boyunca çapı ve yalıtımıyla, bir sisteme bağlı boru oluşturur.
ab-cmd-tray-create-label = Kablo tavası
ab-cmd-tray-create-description = Noktalar boyunca kablo tavası ya da kablo merdiveni oluşturur.
ab-cmd-conduit-create-label = Kablo borusu
ab-cmd-conduit-create-description = Noktalar boyunca kablolar için boru oluşturur.
ab-cmd-run-slope-label = Hatta eğim ver
ab-cmd-run-slope-description = Hatta başına ya da sonuna doğru yüzdeyle belirtilen bir eğim verir.
ab-cmd-run-move-point-label = Hat noktasını taşı
ab-cmd-run-move-point-description = Hattın yolundaki bir noktayı taşır.
ab-cmd-system-create-label = Yeni sistem
ab-cmd-system-create-description = Üfleme havası ya da soğuk kullanım suyu gibi tek bir sınıfta, adı olan bir tesisat sistemi oluşturur.
ab-cmd-system-assign-label = Sisteme ata
ab-cmd-system-assign-description = Hatları taşıdıklarına uygun bir sisteme koyar ya da sisteminden çıkarır.
ab-cmd-system-delete-label = Sistemi sil
ab-cmd-system-delete-description = Bir sistemi siler; hatları sistemsiz olarak kalır.
ab-cmd-run-type-define-label = Hat tipi tanımla
ab-cmd-run-type-define-description = Bir hat tipi tanımlar ya da değiştirir: malzeme, pürüzlülük ve dirsek kayıp katsayısı.
ab-keyword-run-done = Bitir
ab-keyword-run-elevation = Kot
ab-prompt-run-first = Hat: ilk noktayı belirtin.
ab-prompt-run-next = Hat: sonraki noktayı belirtin (yükseklik { $elevation } m) ya da bitirmek için Enter'a basın.
ab-prompt-run-elevation = Hat: kattan yüksekliği girin.
ab-cmd-material-create-label = Yeni Malzeme
ab-cmd-material-create-description = Bir malzeme ekler: adını taşıyan katmanların aldığı renk, kesit deseni ve fiziksel, karbon ve maliyet değerleri.
ab-cmd-material-set-label = Malzemeyi Düzenle
ab-cmd-material-set-description = Bir malzemeyi değiştirir; yeni ad, onu kullanan her tipe yazılır.
ab-cmd-material-delete-label = Malzemeyi Sil
ab-cmd-material-delete-description = Hiçbir tipin kullanmadığı bir malzemeyi siler.
ab-cmd-material-create-missing-label = Tiplerden Malzemeler
ab-cmd-material-create-missing-description = Malzemesi olmayan her katman malzemesi için, grafikleri adından belirlenen bir malzeme oluşturur.
ab-cmd-material-list-label = Malzemeleri Listele
ab-cmd-material-list-description = Malzemeleri grafikleri ve değerleriyle listeler.
ab-cmd-material-color = { $color }, #rrggbb biçiminde yazılmış bir renk değil.
ab-cmd-material-value = { $field } değeri aralık dışında veya seçeneklerden biri değil.
ab-cmd-material-in-use = { $name } malzemesi bir tip tarafından kullanılıyor, silinemez.
ab-cmd-phase-create-label = Yeni faz
ab-cmd-phase-create-description = Diğerlerinin ardına bir çalışma fazı ekler ve yeni elemanların oluşturulacağı faz yapar. Fazı olmayan projede çizilmiş olanlar mevcut yapı sayılır ve yeni yapım için bir faz eklenir.
ab-cmd-phase-set-label = Fazı değiştir
ab-cmd-phase-set-description = Bir fazı yeniden adlandırır veya iş sırasındaki yerini değiştirir.
ab-cmd-phase-delete-label = Fazı sil
ab-cmd-phase-delete-description = Bir fazı siler; elemanları önceki faza geçer.
ab-cmd-phase-set-current-label = Geçerli fazı ayarla
ab-cmd-phase-set-current-description = Yeni elemanların oluşturulacağı fazı seçer.
ab-cmd-element-set-phase-label = Eleman fazlarını ayarla
ab-cmd-element-set-phase-description = Elemanların yapıldığı ve yıkıldığı fazı ayarlar.
ab-cmd-element-demolish-label = Yık
ab-cmd-element-demolish-description = Elemanları geçerli fazda yıkılacak olarak işaretler.
ab-cmd-view-set-phase-label = Görünüm fazını ayarla
ab-cmd-view-set-phase-description = Görünümün hangi fazı ve o fazın hangi işlerini göstereceğini seçer.
ab-cmd-phase-unknown = Belgede böyle bir faz yok.
ab-cmd-phase-order = Bir eleman yapıldığı fazdan önce yıkılamaz.
ab-cmd-phase-name = "{ $name }" faz adı boş, çok uzun veya zaten kullanılıyor.
ab-cmd-phase-limit = Belge alabileceği en çok faz sayısına ulaştı.
ab-prompt-elevator-center = Asansör: kabinin orta noktasını tıklayın.
ab-prompt-elevator-front = Kapıların baktığı yönde bir nokta tıklayın.
ab-prompt-dormer-center = Çatı penceresi: çatıdaki boşluğun orta noktasını tıklayın.
ab-prompt-skylight-center = Çatı ışıklığı: çatıda ortasını tıklayın.
ab-prompt-stair-run-start = Eskizle merdiven, { $run }. kol: ilk rıhtın orta noktasını tıklayın.
ab-prompt-stair-run-end = Eskizle merdiven, { $run }. kol: kolun bitiş noktasını tıklayın.
ab-cmd-section-type-define-label = Kesit Tanımla
ab-cmd-section-type-define-description = Taşıyıcı kesit oluşturur ya da düzenler.
ab-cmd-column-create-label = Kolon
ab-cmd-column-create-description = Bir kata taşıyıcı kolon yerleştirir.
ab-cmd-column-at-grids-label = Akslara Kolon
ab-cmd-column-at-grids-description = Aks çizgilerinin her kesişimine bir kolon yerleştirir.
ab-cmd-column-attach-top-label = Kolon Üstünü Bağla
ab-cmd-column-attach-top-description = Kolon üstlerini bir seviyeye ya da döşemenin altına bağlar veya ayırır.
ab-cmd-retaining-wall-create-label = İstinat Duvarı Oluştur
ab-cmd-retaining-wall-create-description = Toprağı tutan betonarme duvar yapar: yol boyunca bir temel ve yukarı doğru incelen bir perde. Verilmeyen ölçüler yükseklikten çıkar.
ab-prompt-retaining-wall-start = İstinat duvarı: başlangıcını tıklayın.
ab-prompt-retaining-wall-end = Bitişini tıklayın; ön yüz solda kalır.
ab-cmd-column-capital-label = Kolon Başlığı Ver
ab-cmd-column-capital-description = Dik kolonları döşemenin altında başlıkla, kare tablayla veya ikisiyle genişletir.
ab-cmd-floor-ribs-label = Döşeme Dişleri Oluştur
ab-cmd-floor-ribs-description = Yatay döşemelerin altına tek veya iki yönde betonarme diş koyar.
ab-cmd-lintel-create-label = Lento Oluştur
ab-cmd-lintel-create-description = Kapı, pencere ve boşlukların üst başına, iki yanda duvara oturan betonarme lento koyar.
ab-cmd-beam-hole-label = Kirişte Delik Aç
ab-cmd-beam-hole-description = Noktaya en yakın kirişte yuvarlak veya dikdörtgen delik açar ya da kirişlerin deliklerini kaldırır.
ab-prompt-beam-hole-at = Kirişte delik: kirişi deliğin geçeceği yerde tıklayın.
ab-cmd-hole-outside = Delik düz bir kirişin içinde kalmıyor.
ab-cmd-column-lean-label = Kolonu Eğ
ab-cmd-column-lean-description = Seçili kolonları eğer: üstleri tabanlarının yanında durur.
ab-prompt-column-lean-top = Kolonu eğ: ilk seçili kolonun üstünün duracağı yeri tıklayın; tabanını tıklarsanız dikleşir.
ab-cmd-beam-create-label = Kiriş
ab-cmd-beam-create-description = İki nokta arasına kiriş yerleştirir.
ab-cmd-brace-create-label = Çapraz
ab-cmd-brace-create-description = Bir noktanın altından diğerinin üstüne çapraz eleman yerleştirir.
ab-cmd-beam-on-grids-label = Akslara Kiriş
ab-cmd-beam-on-grids-description = Aks çizgileri boyunca kolonlar arasındaki her açıklığa kiriş yerleştirir.
ab-prompt-column-at = Kolon konumu
ab-prompt-beam-start = Kiriş başlangıcı
ab-prompt-beam-end = Kiriş bitişi
ab-cmd-member-move-end-label = Eleman Ucunu Taşı
ab-cmd-member-move-end-description = Bir kolonun ya da kirişin bir ucunu taşır; öteki uç yerinde kalır.
ab-cmd-rebar-check-label = Donatıyı Denetle
ab-cmd-rebar-check-description = Betonarme öğelerin donatısını yönetmelik ve kuvvetlerin istediğiyle karşılaştırır, istinat duvarlarının dengesini denetler.
ab-cmd-beam-crank-label = Kirişi Kır
ab-cmd-beam-crank-description = Seçili kirişlerin eksenini bir noktada yukarı ya da aşağı kırar.
ab-prompt-beam-crank-at = Kirişi kır: ilk seçili kirişin kırılacağı noktayı tıklayın.
ab-prompt-beam-crank-up = Kirişi kır: eksenin orada uçları arasındaki çizgiden ne kadar yukarıda olacağını yazın; aşağısı için eksi değer.
ab-cmd-beam-bend-label = Kirişi Bük
ab-cmd-beam-bend-description = Seçili kirişleri planda bir noktadan geçen yaya çevirir.
ab-prompt-beam-bend-through = Kirişi bük: ilk seçili kirişin geçeceği noktayı tıklayın; uçları arasındaki çizgide bir nokta kirişi düzeltir.
ab-prompt-brace-start = Çapraz alt ucu
ab-prompt-brace-end = Çapraz üst ucu
ab-cmd-section-unknown = "{ $name }" adında bir kesit yok; HEB200, IPE300 ya da 30x50 gibi bir tanım da değil.
ab-cmd-no-grid-crossing = Eleman yerleştirilecek boş bir aks kesişimi ya da kolon açıklığı yok.
ab-cmd-separation-create-label = Mahal ayırıcı
ab-cmd-separation-create-description = Gövdesi olmayan bir duvar gibi mahalleri ve alanları sınırlayan çizgiler çizer.
ab-prompt-separation-first = Ayırıcı çizginin başlangıcı
ab-prompt-separation-next = Sonraki nokta (şu ana kadar { $count })
ab-prompt-measure-first = Ölçümün ilk noktası
ab-prompt-measure-next = Sonraki nokta, bitirmek için Enter (şu ana kadar { $count })
ab-keyword-points-done = Bitir
ab-cmd-area-scheme-create-label = Alan şeması
ab-cmd-area-scheme-create-description = Alan sınırları için bir kural adlandırır: brüt, aks veya net.
ab-cmd-area-create-label = Alan
ab-cmd-area-create-description = Her noktaya bir şemanın alanını koyar; dış hattı ve büyüklüğü çevresindeki duvarları ve ayırıcı çizgileri izler.
ab-prompt-area-first = Alanın içinde bir nokta
ab-prompt-area-next = Sonraki alan (şu ana kadar { $count })
ab-cmd-area-plan-label = Alan planı
ab-cmd-area-plan-description = Mahaller yerine bir şemanın alanlarını gösteren bir plan görünümü oluşturur.
ab-cmd-view-crop-label = Görünümü kırp
ab-cmd-view-crop-description = Bir plan görünümünü dikdörtgene kırpar veya kırpmayı kaldırır
ab-cmd-draw-crop-label = Kırpma çiz
ab-cmd-draw-crop-description = Bir plan görünümünü köşelerinden geçen çokgenle kırpar
ab-cmd-callout-label = Detay görünümü oluştur
ab-cmd-callout-description = Bir planın, kesitin ya da görünüşün bir parçasının büyütülmüş görünümünü oluşturur ve orada işaretler
ab-cmd-dependent-label = Bağlı görünüm oluştur
ab-cmd-dependent-description = Bir plan görünümünü ve açıklamalarını kendi kırpmasıyla izleyen bir görünüm oluşturur
ab-cmd-interior-elevations-label = İç cephe görünüşleri oluştur
ab-cmd-interior-elevations-description = Kapalı bir mahalin dört iç görünüşünü oluşturur
ab-error-view-crop = Kırpma için en az 0,1 m aralıklı iki karşı köşe veya görünümde çizilen öğeler gerekir.
ab-error-room-not-enclosed = İç görünüşler için kapalı bir mahal gerekir.
ab-cmd-terrain-create-label = Arazi
ab-cmd-terrain-create-description = Ölçülen noktalardan bir arazi oluşturur.
ab-cmd-terrain-import-label = Arazi noktaları içe aktar
ab-cmd-terrain-import-description = Her satırında bir x, y, z noktası olan metin dosyasından arazi oluşturur.
ab-cmd-terrain-edit-label = Arazi noktalarını düzenle
ab-cmd-terrain-edit-description = Arazinin noktalarını ekler, taşır ve siler.
ab-cmd-pad-create-label = Yapı platformu
ab-cmd-pad-create-description = Bir sınırın içindeki araziyi verilen kota düzler.
ab-cmd-property-line-create-label = Parsel sınırı
ab-cmd-property-line-create-description = Parsel sınırını köşelerinden veya açıklık açısı ve mesafelerden çizer.
ab-cmd-earthwork-label = Kazı ve dolgu
ab-cmd-earthwork-description = Her platformun kaldırdığı ve eklediği toprağı raporlar.
ab-cmd-point-file = Nokta dosyası çok büyük veya { $line }. satır x, y, z değil.
ab-cmd-parking-short = Hat bir park yeri için bile kısa.
ab-cmd-nothing-sunk = Arazinin içinde kalan temel, duvar ya da döşeme yok: önce üzerlerine araziyi çizin.
ab-cmd-excavate-label = Kazı
ab-cmd-excavate-description = Temellerin, bodrum duvarlarının ve döşemelerin çukurunu çalışma payı ve şevle kazar.
ab-cmd-road-label = Yol
ab-cmd-road-description = Bir eksen boyunca kaldırımlı, köşeleri yuvarlatılmış ve şevli yol serer.
ab-prompt-road-first = Yolun başlangıcı
ab-prompt-road-next = Eksenin sonraki noktası veya Enter
ab-cmd-road-level-label = Yola Kot Ver
ab-cmd-road-level-description = Yola ekseninin bir noktasında kot verir, eğim değişimlerini düşey kurbalarla yuvarlatır.
ab-prompt-road-level-at = Yol kotu: yolun üstünde bir nokta tıklayın.
ab-prompt-road-level-height = Yol kotu: yolun oradaki kotunu yazın.
ab-cmd-road-mark-heights-label = Yol Kotlarını Yaz
ab-cmd-road-mark-heights-description = Yolların kotlarını uçlarına, kavşakların ortasına ve köşelerine yazar.
ab-cmd-shore-label = İksa Yap
ab-cmd-shore-description = Çukurun yanlarını fore kazıklar, başlık kirişi ve ankrajlarla tutar.
ab-cmd-map-ground-label = Arazi haritası
ab-cmd-map-ground-description = Görünümdeki araziyi eğimine, yüksekliğine veya baktığı yöne göre renklendirir.
ab-cmd-travel-no-way = Bu genişlikte oraya giden yol yok.
ab-cmd-travel-no-exit = Bu katta dışarıya açılan kapı ve merdiven yok.
ab-cmd-conveyor-level = Çıkılacak bir üst kot yok.
ab-cmd-travel-path-label = Yürüme yolu
ab-cmd-travel-path-description = Planda iki nokta arasındaki en kısa yürüme yolunu, duvarların ve mobilyaların çevresinden, uzunluğuyla çizer
ab-cmd-travel-escape-label = Kaçış yolları
ab-cmd-travel-escape-description = Her mahalin en uzak noktasından en yakın çıkışa olan yolu ölçer; en uzununu ve sınırı aşanları çizer
ab-cmd-escalator-create-label = Yürüyen merdiven
ab-cmd-escalator-create-description = Bir üst kota çıkan ve üstündeki döşemeyi kesen bir yürüyen merdiven yerleştirir
ab-cmd-moving-walk-create-label = Yürüyen bant
ab-cmd-moving-walk-create-description = Düz ya da az eğimli bir yürüyen bant yerleştirir
ab-prompt-conveyor-start = Alt sahanlığın kenarını tıklayın.
ab-prompt-conveyor-to = Yolun gittiği yönde bir nokta tıklayın.
ab-prompt-terrain-first = İlk arazi noktası
ab-prompt-terrain-next = Sonraki arazi noktası veya Enter
ab-prompt-pad-first = Platformun ilk köşesi
ab-prompt-pad-next = Sonraki köşe veya Enter
ab-prompt-property-line-first = Parselin ilk köşesi
ab-prompt-property-line-next = Sonraki köşe veya Enter
ab-cmd-site-region-label = Zemin bölgesi
ab-cmd-site-region-description = Araziye bir malzemeyle çim, kaldırım veya yol bölgesi serer.
ab-cmd-parking-label = Otopark sırası
ab-cmd-parking-description = Bir hattın soluna, verilen genişlik, uzunluk ve açıyla park yerleri dizer.
ab-prompt-site-region-first = Bölgenin ilk köşesi
ab-prompt-parking-first = Park sırasının başlangıcı
ab-prompt-parking-next = Sıranın sonu, sonraki nokta veya Enter
ab-cmd-family-library-label = Başlangıç kitaplığını yükle
ab-cmd-family-library-description = Yerleşik aileleri yükler: mobilya, sağlık gereçleri, mutfak, kapı, pencere, bitki, otopark ve araçlar.
ab-cmd-footing-create-label = Temel
ab-cmd-footing-create-description = Bir noktaya tekil temel yerleştirir.
ab-cmd-footing-strip-label = Sürekli Temel
ab-cmd-footing-strip-description = İki nokta arasına sürekli temel yerleştirir.
ab-cmd-footing-under-columns-label = Kolon Altı Temeller
ab-cmd-footing-under-columns-description = Temeli olmayan her kolonun altına temel yerleştirir.
ab-cmd-footing-under-walls-label = Duvar Altı Temeller
ab-cmd-footing-under-walls-description = Temeli olmayan her duvarın altına sürekli temel yerleştirir.
ab-cmd-raft-create-label = Radye Temel
ab-cmd-raft-create-description = Noktaların ya da seçili döşemenin sınırında radye temel oluşturur.
ab-cmd-pile-create-label = Kazık
ab-cmd-pile-create-description = Kazık yerleştirir.
ab-cmd-pile-cap-create-label = Kazık Başlığı
ab-cmd-pile-cap-create-description = Kazıklarıyla birlikte kazık başlığı yerleştirir.
ab-prompt-footing-at = Temel konumu
ab-prompt-strip-start = Sürekli temel başlangıcı
ab-prompt-strip-end = Sürekli temel bitişi
ab-prompt-pile-at = Kazık konumu
ab-prompt-pile-cap-at = Kazık başlığı konumu
ab-cmd-system-check-label = Sistemleri denetle
ab-cmd-system-check-description = Açık uçları, sistemsiz hatları ve sınıf çakışmalarını bildirir, bağlantı parçalarını sayar.
ab-cmd-family-services-label = Tesisat ailelerini yükle
ab-cmd-family-services-description = Menfez, ekipman, yağmurlama ve elektrik cihazı ailelerini yükler.
ab-cmd-beam-system-create-label = Kiriş Sistemi
ab-cmd-beam-system-create-description = Bir sınırı aralık kuralına göre kirişlerle doldurur.
ab-cmd-truss-create-label = Makas
ab-cmd-truss-create-description = İki nokta arasına makas yerleştirir.
ab-prompt-truss-start = Makas başlangıcı
ab-prompt-truss-end = Makas bitişi
ab-cmd-circuit-create-label = Yeni devre
ab-cmd-circuit-create-description = Seçili cihazları bir panonun devresine bağlar.
ab-cmd-circuit-set-label = Devreyi değiştir
ab-cmd-circuit-set-description = Bir devrenin cihazlarını, gözünü, sigortasını ya da kesitini değiştirir.
ab-cmd-panel-schedule-label = Pano tablosu
ab-cmd-panel-schedule-description = Bir panonun devrelerini göz sırasıyla ve faz yükleriyle listeler, CSV olarak da verir.
ab-cmd-system-size-preview-label = Boyutları önizle
ab-cmd-system-size-preview-description = Her hattın debisini ve gereken boyutunu gösterir.
ab-cmd-system-size-label = Sistemleri boyutlandır
ab-cmd-system-size-description = Kanal ve borulara debilerinin gerektirdiği boyutu verir.
ab-cmd-circuit-size-label = Devreyi boyutlandır
ab-cmd-circuit-size-description = Bir devrenin sigortasını ve kesitini yüke ve gerilim düşümüne göre seçer.
ab-cmd-rebar-cage-label = Donatı Kafesi
ab-cmd-rebar-cage-description = Seçili kolon ve kirişlere boyuna donatı ve etriye yerleştirir.
ab-cmd-rebar-area-label = Alan Donatısı
ab-cmd-rebar-area-description = Seçili döşeme, duvar ve temellere hasır donatı yerleştirir.
ab-cmd-detail-line-label = Detay çizgisi
ab-cmd-detail-line-description = Tıklanan noktalardan detay çizgileri çizer
ab-cmd-detail-region-label = Taralı bölge
ab-cmd-detail-region-description = Taramalı veya dolu kapalı bir bölge çizer
ab-cmd-detail-mask-label = Maskeleme bölgesi
ab-cmd-detail-mask-description = Arkasındaki modeli örten bir bölge çizer
ab-cmd-detail-component-label = Detay bileşeni
ab-cmd-detail-component-description = Bir yapı parçasının çizimini kendi ölçüsünde bir kez ya da bir yol boyunca tekrarlayarak yerleştirir
ab-cmd-detail-insulation-label = Yalıtım
ab-cmd-detail-insulation-description = İki nokta arasına şilte yalıtım çizer
ab-cmd-detail-break-label = Kesme çizgisi
ab-cmd-detail-break-description = İki nokta arasına kesme çizgisi çizer
ab-cmd-view-plan-region-label = Plan bölgesi
ab-cmd-view-plan-region-description = Planın bir parçasını kendi yüksekliğinden keser
ab-cmd-view-matchline-label = Eşleşme çizgisi
ab-cmd-view-matchline-description = Bir planın paftalar arasında bölündüğü çizgiyi çizer
ab-cmd-view-create-walkthrough-label = Yürüyüş turu
ab-cmd-view-create-walkthrough-description = Planda çizilen yol boyunca göz hizasında yürüyen bir 3D görünüm yapar
ab-cmd-view-set-walkthrough-label = Yürüyüş turunu değiştir
ab-cmd-view-set-walkthrough-description = 3D görünümün yürüyüşüne kamera ekler, son kamerayı çıkarır veya süresini ayarlar
ab-prompt-detail-first = İlk nokta
ab-prompt-detail-next = Sonraki nokta
ab-prompt-detail-done = Bitir
ab-cmd-drafting-label = Yeni detay çizimi görünümü
ab-cmd-drafting-description = Model olmadan detay çizmek için boş bir görünüm oluşturur
ab-cmd-space-set-label = Mahal kullanımı
ab-cmd-space-set-description = Mahallerin bölgesini, kişi sayısını, iç kazançlarını ve sıcaklıklarını ayarlar.
ab-cmd-space-loads-label = Isıtma ve soğutma yükleri
ab-cmd-space-loads-description = Her mahal ve bölgenin ısıtma ve soğutma yükünü listeler.
ab-cmd-run-openings-label = Hat geçişleri
ab-cmd-run-openings-description = Kanal, boru ve tavaların geçtiği duvar ve döşemelerde boşluk açar.
ab-cmd-load-case-create-label = Yük Durumu
ab-cmd-load-case-create-description = Bir yük durumu ekler.
ab-cmd-load-combination-create-label = Yük Kombinasyonu
ab-cmd-load-combination-create-description = Yük durumlarına uygulanacak katsayıları ekler.
ab-cmd-load-create-label = Yük
ab-cmd-load-create-description = Kolon, kiriş ya da döşemeye tekil, çizgisel ya da yayılı yük koyar.
ab-cmd-analytical-check-label = Analitik Modeli Denetle
ab-cmd-analytical-check-description = Analitik modeli kurar ve boşta ucu olan elemanları seçer.
ab-cmd-analytical-solve-label = Çerçeveyi Çöz
ab-cmd-analytical-solve-description = Yükler altında çerçevenin doğrusal analizini yapar.
ab-cmd-analytical-export-label = Analitik Modeli Dışa Aktar
ab-cmd-analytical-export-description = Analitik modeli JSON olarak yazar.
ab-cmd-run-fabrication-label = Askılar ve parçalar
ab-cmd-run-fabrication-description = Her hattın askılarını çubuk boylarıyla ve stok boyuna bölünmüş parçalarını listeler, CSV olarak da verir.
ab-cmd-no-circuit-selected = Önce bir pano ve devrenin cihazlarını seçin.
ab-cmd-option-create-set-label = Yeni seçenek kümesi
ab-cmd-option-create-set-description = Birincil seçeneğiyle bir tasarım alternatifleri kümesi oluşturur.
ab-cmd-option-create-label = Yeni seçenek
ab-cmd-option-create-description = Bir seçenek kümesine alternatif ekler.
ab-cmd-option-rename-label = Seçeneği yeniden adlandır
ab-cmd-option-rename-description = Bir seçenek kümesini veya seçeneği yeniden adlandırır.
ab-cmd-option-show-label = Seçeneği göster
ab-cmd-option-show-description = Bir alternatifi modelde gösterir.
ab-cmd-option-edit-label = Seçeneği düzenle
ab-cmd-option-edit-description = Yeni elemanların bir seçeneğe mi ana modele mi gideceğini seçer.
ab-cmd-option-assign-label = Seçeneğe taşı
ab-cmd-option-assign-description = Elemanları bir seçeneğe veya ana modele taşır.
ab-cmd-option-primary-label = Birincil yap
ab-cmd-option-primary-description = Bir seçeneği kümesinin birincili yapar.
ab-cmd-option-accept-label = Birinciliyi kabul et
ab-cmd-option-accept-description = Birincil seçeneği modele katar, diğerlerini kaldırır.
ab-cmd-option-delete-label = Seçeneği sil
ab-cmd-option-delete-description = Birincil olmayan bir seçeneği elemanlarıyla siler.
ab-option-primary = Birincil seçenek silinemez; önce başka birini birincil yapın.
ab-cmd-revision-create-label = Yeni revizyon
ab-cmd-revision-create-description = Çizim takımına bir revizyon ekler
ab-cmd-revision-set-label = Revizyonu değiştir
ab-cmd-revision-set-description = Bir revizyonun numarasını, tarihini, açıklamasını veya yayın durumunu değiştirir
ab-cmd-revision-issue-label = Revizyonu yayınla
ab-cmd-revision-issue-description = Revizyonu yayınlar; kendisi ve bulutları kilitlenir
ab-cmd-revision-delete-label = Revizyonu sil
ab-cmd-revision-delete-description = Bulutu olmayan bir revizyonu siler
ab-cmd-revision-cloud-label = Revizyon bulutu
ab-cmd-revision-cloud-description = Açık olan son revizyonun değiştirdiği yeri bulutla işaretler
ab-error-revision-issued = Revizyon yayınlandı ve kilitli.
ab-error-revision-has-clouds = Revizyonun bulutları var; önce onları silin.
ab-site-two-heights = x { $x }, y { $y } konumundaki iki arazi noktasının yükseklikleri farklı.
ab-error-detail-points-coincide = Art arda iki nokta aynı.
ab-error-detail-self-crossing = Bölgenin sınırı kendisiyle kesişiyor.
ab-cmd-detail-wall-legend-label = Duvar lejandı
ab-cmd-detail-wall-legend-description = Kullanılan duvar tiplerinin tablosunu yerleştirir
ab-cmd-detail-door-legend-label = Kapı lejandı
ab-cmd-detail-door-legend-description = Kullanılan kapı tiplerinin tablosunu yerleştirir
ab-cmd-detail-window-legend-label = Pencere lejandı
ab-cmd-detail-window-legend-description = Kullanılan pencere tiplerinin tablosunu yerleştirir
ab-cmd-sheet-create-many-label = Yeni paftalar
ab-cmd-sheet-create-many-description = Numara ve ad satırlarından birden çok pafta oluşturur
ab-cmd-sheet-align-view-label = Görünüm penceresini hizala
ab-cmd-sheet-align-view-description = Bir plan görünüm penceresini başka paftadakiyle üst üste gelecek şekilde taşır
ab-cmd-sheet-set-save-label = Pafta setini kaydet
ab-cmd-sheet-set-save-description = Birlikte yayınlanacak paftaların adlı listesini kaydeder
ab-cmd-sheet-set-delete-label = Pafta setini sil
ab-cmd-sheet-set-delete-description = Kayıtlı bir pafta setini siler
ab-cmd-base-plate-label = Taban Levhası
ab-cmd-base-plate-description = Seçili çelik kolonların altına bulonlu taban levhası koyar.
ab-cmd-end-plate-label = Alın Levhası
ab-cmd-end-plate-description = Seçili çelik kirişlere bulonlu alın levhası koyar.
ab-cmd-angle-cleat-label = Köşebentli birleşim
ab-cmd-angle-cleat-description = Seçili çelik kirişlerin uçlarında gövdenin iki yanına köşebent koyar.
ab-cmd-haunch-label = Guseli birleşim
ab-cmd-haunch-description = Seçili çelik kirişlere altı guseli, bulonlu alın levhası koyar.
ab-cmd-splice-label = Ek levhaları
ab-cmd-splice-description = Seçili çelik elemanları aynı doğrultudaki sonraki elemana başlık ve gövde levhalarıyla ekler.
ab-cmd-gusset-label = Bayrak levhası
ab-cmd-gusset-description = Seçili çelik çaprazların uçlarına bulonlu bayrak levhası koyar.
ab-cmd-stiffener-label = Berkitme levhaları
ab-cmd-stiffener-description = Seçili çelik elemanların başlıkları arasına bir çift berkitme levhası koyar.
ab-cmd-cap-plate-label = Başlık levhası
ab-cmd-cap-plate-description = Seçili çelik kolonların tepesine bulonlu başlık levhası koyar.
ab-cmd-fin-plate-label = Gövde Levhası
ab-cmd-fin-plate-description = Seçili çelik kirişlerin gövdesine bulonlu levha koyar.
ab-cmd-view-override-elements-label = Görünümde öğe grafikleri
ab-cmd-view-override-elements-description = Tek tek öğelerin bir görünümdeki rengini, çizgi kalınlığını veya soluklaştırmasını değiştirir
ab-cmd-family-type-unknown = { $name } adında bir aile tipi yok. Bileşenler listesinden seçin.
ab-cmd-annotation-replace-label = Metinlerde bul ve değiştir
ab-cmd-annotation-replace-description = Metin notlarındaki sözcükleri büyük küçük harf ayırmadan, bir görünümde ya da hepsinde değiştirir.
ab-cmd-mass-create-label = Kütle
ab-cmd-mass-create-description = Konsept kütle çizer: bir yükseklik kadar kaldırılan bir dış hat.
ab-cmd-mass-build-label = Kütleden yapı oluştur
ab-cmd-mass-build-description = Kütlenin yüksekliği içindeki katlarda duvarlar, döşemeler ve düz bir çatı oluşturur.
ab-prompt-mass-first = Kütlenin ilk köşesi
ab-prompt-mass-next = Sonraki köşe (şu ana kadar { $count }), bitirmek için Enter
ab-cmd-no-mass-selected = Önce bir kütle seçin.
ab-cmd-mass-no-storey = Kütlenin yüksekliği içinde kat yok.
ab-cmd-mass-no-side = Bu noktanın yakınında bir kütle kenarı yok.
ab-cmd-mass-push-label = Kütle yüzeyini it
ab-cmd-mass-push-description = Kütlenin bir noktaya en yakın kenarını kendine dik olarak kaydırır.
ab-cmd-mass-wall-label = Kütleden duvar
ab-cmd-mass-wall-description = Kütlenin bir kenarı boyunca her kata bir duvar yapar.
ab-cmd-mass-curtain-label = Kütleden giydirme cephe
ab-cmd-mass-curtain-description = Kütlenin bir kenarı boyunca her kata bir giydirme cephe yapar.
ab-prompt-mass-push-at = Kütlenin bir kenarına tıklayın
ab-prompt-mass-push-to = Kenarın gideceği yere tıklayın
ab-prompt-mass-side = Kütlenin bir kenarına tıklayın
ab-cmd-sun-study-label = Gölge Etüdü
ab-cmd-sun-study-description = Seçilen gün ve saatlerin gölgelerini gösteren planlardan bir pafta çizer.
ab-cmd-view-sun-label = Gölgeler
ab-cmd-view-sun-description = Bir plan görünümünde bir yer, tarih ve saatin gölgelerini gösterir; boş olarak yeniden çağrılırsa kapatır.
ab-cmd-annotation-angle-label = Açı ölçüsü
ab-cmd-annotation-angle-description = İki duvar arasındaki açıyı ölçülendirir; duvarları izler.
ab-cmd-annotation-radius-label = Yarıçap ölçüsü
ab-cmd-annotation-radius-description = Yay duvarın yarıçapını ölçülendirir; duvarı izler.
ab-cmd-annotation-diameter-label = Çap ölçüsü
ab-cmd-annotation-diameter-description = Yay duvarın çemberinin çapını ölçülendirir; duvarı izler.
ab-cmd-annotation-arc-label = Yay uzunluğu ölçüsü
ab-cmd-annotation-arc-description = Yay duvarın uzunluğunu ölçülendirir; duvarı izler.
ab-prompt-annotation-replace-find = Aranacak metni girin
ab-prompt-annotation-replace-with = Yeni metni girin
ab-cmd-view-color-rooms-label = Odaları renklendir
ab-cmd-view-color-rooms-description = Bir plan görünümündeki odaları ada, bölüme, alana ya da başka bir değere göre renklendirir, lejantıyla birlikte.
ab-cmd-wall-shape = Bu noktalar ve değerlerden duvar çıkmıyor: bir kenar duvardan kısa kalırdı.
ab-cmd-outline-shape = Bu değerler bir şekil vermiyor: bir kenar çok kısa kalır ya da çokgen 3 ile 64 arasında kenar alır.
ab-cmd-wall-tight = Yay bu duvar için çok dar: yay duvarın iç yüzünde yarıçap en az 5 cm olmalı. Daha büyük bir yarıçap ya da daha ince bir duvar kullanın.
ab-cmd-wall-draw-label = Duvar Şekli
ab-cmd-wall-draw-description = Öteleme, köşe yarıçapı ve duvar değerleriyle bir şekil biçiminde (dikdörtgen, çokgen, daire veya merkezli yay) duvarları tek adımda yerleştirir.
ab-keyword-wall-offset = Öteleme
ab-keyword-wall-radius = Köşe yarıçapı
ab-keyword-wall-join = Birleştir
ab-keyword-wall-sides = Kenar sayısı
ab-prompt-wall-offset = Çizilen şekilden öteleme
ab-prompt-wall-radius = Köşe yarıçapı
ab-prompt-wall-sides = Kenar sayısı
ab-prompt-draw = { $storey } üzerinde duvarlar: { $step ->
        [corner] bir köşe belirtin
        [opposite] karşı köşeyi belirtin ya da genişlik ve derinlik yazın
        [center] merkezi belirtin
        [vertex] bir köşe belirtin ya da yarıçapı yazın
        [side] bir kenarın ortasını belirtin ya da yarıçapı yazın
        [rim] daire üzerinde bir nokta belirtin ya da yarıçapı yazın
        [arc_start] yayın başlangıcını belirtin
        [arc_far] yayın diğer ucunu belirtin
        [arc_through] yay üzerinde bir nokta belirtin ya da yarıçapı yazın
        [tail] yayın çıktığı yönün gerisinde bir nokta belirtin
        [fillet_first] ilk duvarın kalacak kısmına tıklayın
        [fillet_other] diğer duvarın kalacak kısmına tıklayın
        [pick_line] bir çizginin yanına tıklayın: duvar çizgi boyunca, iç yüzü tıklanan tarafta olur
        [pick_face] bir yüzün yanına tıklayın: duvar tıklanan tarafta yüze dayanır
        [path_start] ilk noktayı belirtin
        [path_next] sonraki noktayı belirtin
        [path_more] sonraki noktayı belirtin ya da bitirmek için Enter'a basın
       *[arc_end] yayın bitişini belirtin
    } { $shape ->
        [fillet] (köşe yarıçapı { $radius })
       *[other] (kalınlık { $thickness }, { $bound ->
        [level] üst kot { $top }
       *[free] yükseklik { $height }
    }, öteleme { $offset }{ $location ->
        [face] { "" }
        [exterior] , çizgi dış yüz
        [interior] , çizgi iç yüz
        [core_center] , çizgi çekirdek ekseni
        [core_exterior] , çizgi çekirdek dış yüzü
        [core_interior] , çizgi çekirdek iç yüzü
       *[other] , çizgi eksen
    }{ $join ->
        [false] , köşeler ayrık
       *[other] { "" }
    }{ $rounded ->
        [yes] , köşe yarıçapı { $radius }
       *[other] { "" }
    }{ $shape ->
        [polygon] , { $sides } kenar
        [polygon_outside] , { $sides } kenar
       *[other] { "" }
    }{ $location ->
        [face] { "" }
       *[other] { $flip ->
            [true] , çevrilmiş
           *[other] { "" }
        }
    })
    }
ab-keyword-outline-rectangle = Dikdörtgen
ab-keyword-outline-polygon = Çokgen
ab-keyword-outline-circle = Daire
ab-keyword-outline-sides = Kenar sayısı
ab-prompt-outline-sides = Çokgenin kenar sayısı
ab-prompt-outline-point = { $shape ->
    [polygon] { $step ->
        [first] { $sides } kenarlı çokgen: merkezi belirtin
       *[second] { $sides } kenarlı çokgen: bir köşeyi belirtin
    }
    [circle] { $step ->
        [first] Daire: merkezi belirtin
       *[second] Daire: üzerinde bir nokta belirtin
    }
   *[rectangle] { $step ->
        [first] Dikdörtgen: bir köşeyi belirtin
       *[second] Dikdörtgen: karşı köşeyi belirtin
    }
}
ab-cmd-annotation-chain-label = Zincir ölçü
ab-cmd-annotation-chain-description = İstenen sayıda nokta arasında, tek çizgi üzerinde birbirini izleyen ölçüler çizer.
ab-cmd-annotation-baseline-label = Kademeli ölçü
ab-cmd-annotation-baseline-description = Her noktanın ilk noktadan uzaklığını üst üste dizilen çizgilerde ölçülendirir.
ab-cmd-annotation-ordinate-label = Ordinat ölçü
ab-cmd-annotation-ordinate-description = Her noktanın ilk noktadan uzaklığını uzatma çizgisinin ucuna yazar.
ab-cmd-annotation-dimension-style-label = Ölçü stili
ab-cmd-annotation-dimension-style-description = Bir görünümün, görünüm verilmezse bütün görünümlerin ölçülerinin uç işaretini, yazı yüksekliğini, ondalık sayısını ve birimini ayarlar.
ab-cmd-title-block-save-label = Anteti Kaydet
ab-cmd-title-block-save-description = Bir antet tipi oluşturur veya değiştirir: kâğıttaki yeri ve kendi satırlarınız.
ab-cmd-title-block-delete-label = Anteti Sil
ab-cmd-title-block-delete-description = Bir antet tipini siler; paftaları hazır antete döner.
ab-cmd-sheet-set-title-block-label = Paftalara Antet Ver
ab-cmd-sheet-set-title-block-description = Adı verilen paftalara veya bütün paftalara bir antet tipi verir.

# Projede çizilen gövdeler
ab-cmd-family-draw-label = Gövde çiz
ab-cmd-family-draw-description = Yerinde bir gövde çizer: bir yükseklikle yükseltilen, düz veya üstü daha küçük ya da daha büyük bir ana hat. Yüksekliği parametre olan bir aile olur ve çizildiği yere yerleşir.
ab-cmd-family-turn-label = Döndürülmüş gövde
ab-cmd-family-turn-description = Planda çizilen yarım kesiti sol kenarı çevresinde bir tur döndürür. Çizimde yukarı, gövdede yukarıdır.
ab-cmd-family-sweep-label = Yol boyunca gövde
ab-cmd-family-sweep-description = Planda çizilen bir yol boyunca bir kesit taşır: genişliği ve yüksekliği olan bir dikdörtgen ya da bir daire. Köşeler gönyelidir veya corner_radius ile yuvarlanır. Çizildiği yere yerleşen bir aile olur.
ab-prompt-family-sweep-first = Yolun ilk noktası
ab-cmd-family-draw-add-label = Gövdeye ekle
ab-cmd-family-draw-add-description = Seçili bileşenin ailesine, bir yükseklikle yükseltilen bir ana hat ekler. O ailenin bütün bileşenleri değişir.
ab-cmd-family-draw-cut-label = Boşluk aç
ab-cmd-family-draw-cut-description = Seçili bileşenin ailesini bir ana hatla alttan üste keser. O ailenin bütün bileşenleri değişir.
ab-cmd-component-span-label = Noktalar arası bileşen
ab-cmd-component-span-description = Her noktadan sonrakine bir bileşen yerleştirir; bileşenin Uzunluk örnek parametresi aradaki mesafeyi alır. Tip verilmezse dikmeleri uzunlukla çoğalan korkuluklu bir pano yerleştirir.
ab-prompt-family-draw-first = Gövdenin ilk köşesi
ab-prompt-family-turn-first = Yarım kesitin ilk köşesi; sol kenarı eksendir
ab-prompt-family-draw-add-first = Eklenen gövdenin ilk köşesi
ab-prompt-family-draw-cut-first = Kesiğin ilk köşesi
ab-prompt-component-span-first = İlk nokta
ab-prompt-component-span-next = Sonraki nokta (şimdiye kadar { $count }), bitirmek için Enter
ab-cmd-annotation-tag-match-label = Etiketleri eşitle
ab-cmd-annotation-tag-match-description = Seçili etiketin çerçevesini ve metnini aynı tür öğelerdeki bütün etiketlere verir.
ab-cmd-annotation-arrange-label = Etiketleri ayır
ab-cmd-annotation-arrange-description = Bir görünümde başka bir yazının ya da çizginin üstüne gelen her etikete öğesinin yakınında boş bir yer verir.
ab-cmd-analysis-settings-label = İklim ve bina değerleri
ab-cmd-analysis-settings-description = Yıllık değerlerin hesaplandığı iklimi, U değerlerini, cihazları ve camı ayarlar.
ab-cmd-analysis-energy-label = Yıllık enerji
ab-cmd-analysis-energy-description = Bir yılın enerjisini ay ve mahal olarak hesaplar.
ab-cmd-analysis-carbon-label = Binanın karbonu
ab-cmd-analysis-carbon-description = Malzemelerin ve yıllık enerjinin karbonunu listeler.
ab-macro-empty = Makro yapılacak bir adım yok. Önce bir işlem yapın; dosya açmak ve görünümü değiştirmek adım bırakmaz.
ab-macro-too-long = Bir makroda en çok { $max } adım olur.
ab-macro-unreadable = Bu, bu sürümün okuyabildiği bir makro değil.
ab-macro-select = Makro { $count } öğe üzerinde çalışır. O kadar ya da katı kadar öğe seçin.
ab-macro-select-first = Makronun kaydedildiği öğe burada yok. Öğeleri seçip yeniden çalıştırın.
ab-macro-missing = Projede makronun kullandığı “{ $name }” yok.
ab-macro-unknown = “{ $name }” adında bir makro yok.
ab-cmd-graph-save-label = Düğüm grafiğini kaydet
ab-cmd-graph-save-description = Bir grafiğin düğümlerini ve bağlantılarını projede saklar.
ab-cmd-graph-delete-label = Düğüm grafiğini sil
ab-cmd-graph-delete-description = Bir düğüm grafiğini siler; yaptığı elemanlar kalır.
ab-cmd-element-renumber-along-label = Çizgi Boyunca Numarala
ab-cmd-element-renumber-along-description = Mahal, kapı, kolon ve öteki öğeleri bir çizginin geçtiği sırayla numaralar.
ab-prompt-renumber-first = Öğelerden geçen çizginin başlangıcı
ab-prompt-renumber-next = Sonraki nokta (şu ana kadar { $count }), numaralamak için Enter
ab-cmd-key-table-save-label = Anahtar çizelgesini kaydet
ab-cmd-key-table-save-description = Mahal adı gibi anahtarları, öğelerinin alması gereken değerlerle birlikte saklar.
ab-cmd-key-table-delete-label = Anahtar çizelgesini sil
ab-cmd-key-table-delete-description = Bir anahtar çizelgesini siler. Öğeler değerlerini korur.
ab-cmd-key-table-apply-label = Anahtar çizelgesini uygula
ab-cmd-key-table-apply-description = Öğelere anahtarlarının değerlerini verir.
ab-cmd-key-table-not-found = { $name } adında bir anahtar çizelgesi yok.
ab-cmd-annotation-restore-label = Ölçüyü düzelt
ab-cmd-annotation-restore-description = Kilitli ya da eşit aralıklı ölçünün öğelerini, ölçü yeniden tutana kadar taşır.
ab-cmd-dimension-holds = Kilitli ya da eşit aralıklı bir ölçü buna izin vermiyor: bir öğe ölçünün gerektirdiği yere gidemiyor. Önce ölçüyü serbest bırakın.
ab-cmd-element-split-layers-label = Katmanlarına ayır
ab-cmd-element-split-layers-description = Çekirdeğin dışındaki her katmanı, bulunduğu yerde ayrı bir duvar ya da döşeme yapar.
ab-cmd-no-layers-to-split = Burada ayrılacak bir şey yok: tipinde çekirdek dışında katman olan düz duvarlar ya da döşemeler seçin.
ab-cmd-nothing-to-skin = Önce çatı, tonoz, kubbe ya da duvar seçin; giydirme cephenin zaten kendi panelleri vardır.
ab-cmd-skin-set-label = Cam Çatı ya da Cephe Kaplaması
ab-cmd-skin-set-description = Çatı, tonoz ve kubbeleri kayıtlar üzerinde cama çevirir, duvarların önüne kaplama panelleri koyar; ızgarayı bir giydirme cephe tipinden alır. Değiştirir ve kaldırır da.
ab-type-wall-glass-roof = Cam Çatı
ab-type-wall-cladding = Cephe Kaplaması

ab-cmd-no-lamp = Bu tip ışık vermiyor.
ab-cmd-electric-settings-label = Elektrik ayarları
ab-cmd-electric-settings-description = Aynı anda çekilen yük oranlarını, odalarda istenen aydınlığı ve panoların faz sayısını belirler.
ab-cmd-panel-balance-label = Fazları dengele
ab-cmd-panel-balance-description = Panonun devrelerini, fazları birbirine yakın yük taşıyacak biçimde başka yuvalara taşır.
ab-cmd-light-layout-label = Lambaları yerleştir
ab-cmd-light-layout-description = Odalara, istenen aydınlığı veren lamba sıralarını var olan lambaların yerine koyar.
ab-cmd-panel-report-label = Pano raporu
ab-cmd-panel-report-description = Her panonun kurulu gücünü, talep gücünü, fazlarını ve ana şalterini listeler.
ab-cmd-light-report-label = Aydınlatma raporu
ab-cmd-light-report-description = Her odanın aydınlığını istenen aydınlıkla birlikte listeler.
ab-cmd-detail-insert-label = Detay yerleştir
ab-cmd-detail-insert-description = Kitaplıktaki bir detayın öğelerini bir plana ya da detay çizimine yerleştirir.
ab-cmd-view-detach-label = Görünümü modelden ayır
ab-cmd-view-detach-description = Bir görünümün gösterdiğini, artık modelle değişmeyen ayrı bir detay çizimi olarak çizer.
ab-cmd-view-check-source-label = Kaynak görünümle karşılaştır
ab-cmd-view-check-source-description = Bağımsız bir çizimin alındığı görünümün şimdi başka bir şey çizip çizmediğini söyler.
ab-cmd-keynote-set-label = Anahtar notu ayarla
ab-cmd-keynote-set-description = Projeye bir anahtar not ekler ya da birini değiştirir.
ab-cmd-keynote-delete-label = Anahtar notları sil
ab-cmd-keynote-delete-description = Anahtar notları projeden çıkarır; çizimlerdeki anahtarlar kalır.
ab-cmd-keynote-not-found = Projede bu anahtar notların hiçbiri yok.
ab-cmd-detail-keep-component-label = Detay bileşeni sakla
ab-cmd-detail-keep-component-description = Çizgi, alan ve maskeleri projenin bir bileşeni olarak saklar. Var olan bir bileşenin adı verilirse her yerde o değişir.
ab-cmd-detail-delete-component-label = Detay bileşeni sil
ab-cmd-detail-delete-component-description = Projenin hiçbir çizimde kullanılmayan bir detay bileşenini siler.
ab-cmd-detail-follow-label = Öğeyi izlesin
ab-cmd-detail-follow-description = Bir görünümdeki detay parçalarının modeldeki bir öğeyle birlikte taşınıp dönmesini ya da yeniden yerinde kalmasını sağlar.
ab-cmd-detail-part-not-found = Projede böyle bir detay bileşeni yok.
ab-cmd-detail-part-empty = Bileşen için çizgi, alan ya da maske seçin.
ab-cmd-detail-part-used = Bileşen hâlâ { $count } yerde duruyor. Önce onları silin.
ab-cmd-detach-size = Görünüm { $items } öğe çiziyor; bağımsız bir çizimde 1 ile { $most } arasında öğe olur. Önce görünümü daha küçük bir parçaya kırpın.
ab-cmd-system-pressure-label = Basınç kayıpları
ab-cmd-system-pressure-description = Kanal ve boruların her uca kadar kaybettiği basıncı, gereken fan ya da pompayı ve kısılması gereken basıncı raporlar.
ab-cmd-egress-report-label = Yangın güvenliğini denetle
ab-cmd-egress-report-description = Her odanın merdivenlerden dışarı kaçış yolunu, kişi sayısına göre kapı ve merdiven genişliklerini, katların çıkış sayısını ve yangın bölgeleri arasında dayanmayanları raporlar.
ab-cmd-egress-set-zone-label = Yangın bölgesini ayarla
ab-cmd-egress-set-zone-description = Odaları bir yangın bölgesine alır ya da bölgesinden çıkarır.
ab-cmd-classification-set-label = Sınıflandırma kodu ver
ab-cmd-classification-set-description = Kategorilere, öğe tiplerine ya da öğelere bir sınıflandırma sisteminin kodunu verir; kod IFC dosyasına yazılır. Kod verilmezse var olan kalkar.
ab-cmd-requirement-set-label = IFC dosyası için gereksinim belirle
ab-cmd-requirement-set-description = Projenin bir kuralını ekler ya da değiştirir: bir kategorinin öğelerinin IFC dosyasında taşıması gereken özellik, öznitelik, sınıflandırma kodu ya da malzeme.
ab-cmd-requirement-delete-label = IFC dosyasının gereksinimlerini sil
ab-cmd-requirement-delete-description = Projenin IFC dosyası için kurallarını numaralarıyla siler.
ab-cmd-plant-label = Bitkilendirme
ab-cmd-plant-description = Bir çizgi boyunca ya da bir alanın içine eşit aralıklarla, araziye oturan bitkiler dizer.
ab-prompt-plant-first = Sıranın başlangıcı ya da alanın bir köşesi
ab-prompt-plant-next = Sonraki nokta veya Enter; alanı doldurmak için sınırı kapat
ab-cmd-plant-count = Burada { $count } bitkiye yer var. Bir seferde 1 ile 2.000 arasında bitki dizilebilir.
ab-cmd-price-list-not-found = { $name } adında bir fiyat listesi yok.
ab-cmd-no-bill = Projede saklanacak bir keşif özeti yok.
ab-cmd-price-list-use-label = Listenin fiyatlarını kullan
ab-cmd-price-list-use-description = İş kalemlerine, poz numaralarına göre kitaplıktaki bir listenin fiyatlarını verir.
ab-cmd-price-list-take-label = Listeden keşfe ekle
ab-cmd-price-list-take-description = Fiyat kitaplığındaki bir listenin işlerinden iş kalemi oluşturur.
ab-cmd-price-list-delete-label = Fiyat listesini sil
ab-cmd-price-list-delete-description = Kitaplıktaki bir listeyi siler; keşif fiyatlarını korur.
ab-cmd-bill-keep-label = Keşfi sakla
ab-cmd-bill-keep-description = Keşfi miktarları ve fiyatlarıyla bugünkü hâliyle saklar; sonrakiler onunla karşılaştırılır.
ab-cmd-bill-compare-label = Keşif karşılaştır
ab-cmd-bill-compare-description = Keşfi fiyat listeleri ve saklanan keşiflerle kalem kalem ve toplamda yan yana koyar.
ab-cmd-share-hangers-label = Ortak Askılar
ab-cmd-share-hangers-description = Yan yana giden hatları ortak profillere asar ya da onlara yeniden kendi askılarını verir.
ab-cmd-two-runs = Yan yana giden iki veya daha çok kanal, boru ya da tava seçin.
ab-cmd-panel-protection-label = Sigorta Denetimi
ab-cmd-panel-protection-description = Her panoda ve hatta kısa devre akımını hesaplar, sigortaları ve iletkenleri onunla denetler.
ab-cmd-panel-protect-label = Hatları Koru
ab-cmd-panel-protect-description = Hatlara, sigorta denetiminin istediği kaçak akım korumalarını ve iletken kesitlerini verir.

ab-cmd-work-item-analyze-label = Birim Fiyatı Analiz Et
ab-cmd-work-item-analyze-description = Bir pozun bir birimi için gereken işçilik, malzeme ve makineyi genel gider ve kârla saklar, poza bunlardan çıkan fiyatı verir.
ab-cmd-reprice-label = Analizlerde Fiyat Değiştir
ab-cmd-reprice-description = İşçilik, malzeme ya da makine fiyatını bütün birim fiyat analizlerinde değiştirir; fiyat yazılır ya da bir listeden alınır.
ab-cmd-payment-save-label = Hakedişi Kaydet
ab-cmd-payment-save-description = Bir öncekinin kaldığı yerden yeni bir hakediş yapar ya da bir hakedişin yapılan miktarlarını, KDV'sini ve kesintilerini değiştirir.
ab-cmd-payment-delete-label = Son Hakedişi Sil
ab-cmd-payment-delete-description = Son hakedişi siler.
ab-cmd-contact-set-label = Kişi kaydet
ab-cmd-contact-set-description = Projeye bir kişi ekler ya da e-posta adresiyle bulunan kişiyi değiştirir.
ab-cmd-contact-delete-label = Kişiyi sil
ab-cmd-contact-delete-description = Bir kişiyi projeden çıkarır.
ab-cmd-no-ceiling-grid = Hiçbir tavanın ızgarası yok. Önce tavan tipine karo ölçüsü verin.
ab-cmd-room-set-tiling-label = Mahalleri karola
ab-cmd-room-set-tiling-description = Mahallerin zeminine ya da duvarlarına karo döşer; uzunluk verilmezse yüzeyin karosu kalkar.
ab-cmd-ceiling-center-grid-label = Tavan ızgarasını ortala
ab-cmd-ceiling-center-grid-description = Tavan ızgarasını, karşılıklı duvarlardaki kesimler eşit ve olabildiğince geniş olacak biçimde kaydırır.
ab-cmd-ceiling-align-fixtures-label = Armatürleri tavan ızgarasına oturt
ab-cmd-ceiling-align-fixtures-description = Izgaralı tavanların altındaki lambaları, menfezleri ve yağmurlama başlıklarını panellerin ortasına taşır.
ab-cmd-storey-set-typical-label = Tipik katı ayarla
ab-cmd-storey-set-typical-description = Bir katı aynı binadaki başka bir katla aynı yapar, onunla birlikte değişir; başka kat verilmezse kat yeniden bağımsız olur.
ab-cmd-storey-add-typical-label = Tipik kat ekle
ab-cmd-storey-add-typical-description = Bir katın üstüne onunla aynı olan ve onunla birlikte değişen katlar ekler. Üsttekiler yukarı kayar.
ab-cmd-typical-edited = { $storey }, { $name } ile aynı. Bunu { $name } katında değiştirin ya da { $storey } katını bağımsız yapın.
ab-cmd-typical-chain = Kat, { $name } katına bağlanamaz: tipik kat bağımsızdır ve aynı binadadır.
ab-cmd-typical-not-empty = { $name } boş değil (öğe: { $count }). Yerlerine yenilerinin gelebileceğini belirtin.
ab-cmd-typical-count = Bir kerede en az 1, en çok { $most } kat ekleyin.
ab-cmd-programme-set-label = Yapım programını ayarla
ab-cmd-programme-set-description = Yapım programını saklar: birbirini izleyen, iş günü süreli işler ve her birinin yaptığı öğeler.
ab-cmd-programme-draft-label = Yapım programı taslağı
ab-cmd-programme-draft-description = Modelden ilk yapım programını çıkarır: kat kat, temelden donatılara.
ab-cmd-programme-report-label = Yapım programı raporu
ab-cmd-programme-report-description = Her işin günlerini, hangilerinin kritik olduğunu ve kaç öğe yaptığını söyler.
ab-cmd-programme-export-label = Yapım programını dışa aktar
ab-cmd-programme-export-description = İşleri günleriyle bir CSV dosyasına yazar.
ab-cmd-programme-there = Projenin bir yapım programı var. Yerine yenisinin gelebileceğini belirtin.
ab-cmd-programme-empty = Yapılacak bir şey ya da projede yapım programı yok.
ab-programme-unsound = Her işin adı olmalı, tarih 2027-03-01 gibi yazılmalı, haftada en az bir iş günü olmalı ve işler birbirini döngüyle beklememeli.
