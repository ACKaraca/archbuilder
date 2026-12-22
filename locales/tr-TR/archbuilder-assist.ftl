# archbuilder-assist iletileri: hata kodları ve komut etiketleri. Tanımlayıcılar locales/en-US/archbuilder-assist.ftl ile aynıdır.

ab-assist-brief-invalid = { $field } değeri { $low } ile { $high } arasında olmalı.
ab-assist-rules-unknown = { $name } adında bir kural kümesi yok.
ab-assist-rules-invalid = Kural kümesi okunamıyor.
ab-assist-program-too-large = Mahaller sığmıyor. Kat sayısını artırın ya da daha az alan isteyin.
ab-assist-no-layout = Bu değerlere uyan bir yerleşim yok. Alanı, kat sayısını ya da mahalleri değiştirin.
ab-assist-step-failed = Bina oluşturulmadı: { $command } reddedildi ({ $reason }). Hiçbir şey değişmedi.
ab-assist-plan-refused = Plan, sağlanması gereken bir kurala uymuyor; bu yüzden oluşturulmadı.

# archbuilder-assist iletileri: model sağlayıcıları ve asistan
# (crates/archbuilder-assist/src).

ab-assist-config-invalid = Asistanın sağlayıcı ayarı "{ $setting }" kullanılamıyor.
ab-assist-insecure-url = Sağlayıcının adresi https ile başlamalıdır; yalnızca bu bilgisayarda çalışan bir model için http kullanılabilir.
ab-assist-key-missing = Sağlayıcının anahtarını tutması gereken { $variable } ortam değişkeni tanımlı değil.
ab-assist-unreachable = Sağlayıcıya ulaşılamadı veya bağlantı koptu.
ab-assist-timeout = Sağlayıcı zamanında yanıt vermedi.
ab-assist-key-refused = Sağlayıcı anahtarı kabul etmedi (durum { $status }).
ab-assist-provider-busy = Sağlayıcı meşgul veya kullanım sınırına ulaşıldı (durum { $status }). { $message }
ab-assist-provider-error = Sağlayıcı bir hatayla yanıt verdi (durum { $status }). { $message }
ab-assist-reply-invalid = Sağlayıcının yanıtı okunamadı. Sağlayıcı türü ile adresin birbirine uyduğunu denetleyin.
ab-assist-reply-too-large = Sağlayıcının yanıtı çok büyük.
ab-assist-stale = Öneri hazırlandıktan sonra belge değişti. Güncel durum için yeniden isteyin.
ab-assist-out-of-reach = Öneri şu öğeyi değiştiremez: { $object }. Öğe korunuyor veya isteğin kapsamı dışında.
ab-assist-too-many-changes = Bir öneri en fazla { $limit } nesneye dokunabilir.
