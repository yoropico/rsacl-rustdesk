import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/desktop/pages/rsacl_page.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, dynamic> dealer(String phase, {String number = '157690666'}) => {
      'edition': 'dealer',
      'phase': phase,
      'number': number,
      'until': '',
      'target': 'DEALER-PC',
      'helper': '홍길동',
      'error': '연결 번호를 받지 못했습니다.\n\n인터넷에 연결되어 있는지 확인해 주세요.',
    };

void main() {
  setUpAll(() async {
    final font = FontLoader('RsaclPretendard');
    for (final w in ['Regular', 'Medium', 'SemiBold', 'Bold']) {
      font.addFont(rootBundle.load('assets/rsacl/Pretendard-$w.otf'));
    }
    await font.load();
  });

  Future<void> pump(WidgetTester tester, Map<String, dynamic> state) async {
    await tester.binding.setSurfaceSize(kRsaclWindowSize);
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
        MaterialApp(home: RsaclCard(state: state, onQuit: () {})));
  }

  testWidgets('dealer: the ID stands in threes on one line', (tester) async {
    for (final (id, shown) in [
      ('157690666', '157 690 666'),
      ('16824222', '16 824 222'),
      ('1234567890', '1 234 567 890'),
    ]) {
      await pump(tester, dealer('ready', number: id));
      expect(find.text('연결 번호'), findsOneWidget);
      final number = tester.getRect(find.text(shown));
      expect(number.left, greaterThanOrEqualTo(32));
      expect(number.right, lessThanOrEqualTo(kRsaclWindowSize.width - 32));
      expect(
          find.text(
              'RS오토메이션 담당자에게 이 번호를 알려 주세요.\n담당자가 연결하면 뜨는 창에서 [수락]을 누르세요.'),
          findsOneWidget);
      expect(find.text('담당자 연결을 기다리는 중'), findsOneWidget);
      expect(find.text('DEALER-PC'), findsOneWidget);
      expect(find.textContaining('까지 유지'), findsNothing);
      expect(find.textContaining('접수 번호'), findsNothing);
    }
  });

  testWidgets('dealer: wait, connected and error', (tester) async {
    await pump(tester, dealer('wait', number: ''));
    expect(find.text('연결 번호'), findsOneWidget);
    expect(find.text('번호를 받는 중…'), findsOneWidget);
    await pump(tester, dealer('connected'));
    expect(find.text('홍길동 님이 연결했습니다'), findsOneWidget);
    expect(find.text('연결 번호 157 690 666'), findsOneWidget);
    await pump(tester, dealer('error', number: ''));
    expect(find.text('인터넷에 연결되어 있는지 확인해 주세요.'), findsOneWidget);
  });

  testWidgets('employee: the card is as before', (tester) async {
    final state = {
      'edition': 'employee',
      'phase': 'ready',
      'number': '4821',
      'until': '14:40',
      'target': 'OFFICE-PC',
    };
    await pump(tester, state);
    expect(find.text('접수 번호'), findsOneWidget);
    expect(find.text('4821'), findsOneWidget);
    expect(find.text('IT팀에 이 번호를 알려 주세요.\n담당자가 연결하면 뜨는 창에서 [수락]을 누르세요.'),
        findsOneWidget);
    expect(find.text('14:40까지 유지 · OFFICE-PC'), findsOneWidget);
    await pump(tester, {...state, 'phase': 'connected', 'helper': '홍길동'});
    expect(find.text('접수 번호 4821'), findsOneWidget);
  });
}
